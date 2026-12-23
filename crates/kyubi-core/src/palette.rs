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
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit block is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]
use crate::rich_text::{Rgb, linear, luminance};
#[cfg(verus_only)]
use crate::rich_text::{spec_linear, spec_luminance};
#[cfg(verus_only)]
use crate::theme::{Need, spec_hue, spec_meets};
use crate::theme::{ThemeColours, hue_of};
#[cfg(verus_only)]
use vstd::arithmetic::div_mod::{lemma_fundamental_div_mod_converse, lemma_hoist_over_denominator};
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

/// PX-1. Whether `lab` holds the Oklab `spec_lab` gives `colour`.
spec fn spec_lab_is(lab: (i64, i64, i64), colour: Rgb) -> bool {
    &&& lab.0 as int == spec_lab(colour).0
    &&& lab.1 as int == spec_lab(colour).1
    &&& lab.2 as int == spec_lab(colour).2
}

/// PX-1. The bounds every colour's Oklab keeps, in millionths.
spec fn spec_lab_bounded(lab: (i64, i64, i64)) -> bool {
    &&& -3_000_000 <= lab.0 <= 3_000_000
    &&& -3_000_000 <= lab.1 <= 3_000_000
    &&& -3_000_000 <= lab.2 <= 3_000_000
}

/// PX-5. The square of the distance of two Oklab values, as
/// `spec_distance2` computes it of their colours.
spec fn spec_lab_distance2(one: (i64, i64, i64), other: (i64, i64, i64)) -> int {
    (one.0 - other.0) * (one.0 - other.0) + (one.1 - other.1) * (one.1 - other.1) + (one.2
        - other.2) * (one.2 - other.2)
}

/// PX-4. Points held as machine numbers, as points of whole numbers.
spec fn spec_points_of(points: Seq<(u32, i64, i64)>) -> Seq<(int, int, int)> {
    points.map_values(|p: (u32, i64, i64)| (p.0 as int, p.1 as int, p.2 as int))
}

/// What `expand_palette` reads once of the anchors and the surfaces, for
/// every colour of the grid.
struct AnchorsRead {
    /// Each anchor's hue (UC-3), Oklab lightness and chroma (PX-1).
    points: Vec<(u32, i64, i64)>,
    /// Each anchor's Oklab.
    labs: Vec<(i64, i64, i64)>,
    /// Each anchor's luminance (HS-7).
    lums: Vec<u64>,
    /// The luminance of `background`, `surface`, `surface_raised` and
    /// `overlay`.
    surfaces: (u64, u64, u64, u64),
}

/// Whether `read` is what `read_anchors` reads of `anchors` and `theme`.
spec fn spec_read(read: AnchorsRead, anchors: Seq<Rgb>, theme: ThemeColours) -> bool {
    &&& read.points@.len() == anchors.len()
    &&& read.labs@.len() == anchors.len()
    &&& read.lums@.len() == anchors.len()
    &&& forall|i: int|
        0 <= i < anchors.len() ==> (#[trigger] read.points@[i]).0 as int == spec_hue(anchors[i])
            && read.points@[i].0 < 36_000 && read.points@[i].1 as int == spec_lightness(anchors[i])
            && read.points@[i].2 as int == spec_chroma(anchors[i]) && -5_000_000
            <= read.points@[i].1 <= 5_000_000 && -5_000_000 <= read.points@[i].2 <= 5_000_000
    &&& forall|i: int|
        0 <= i < anchors.len() ==> spec_lab_is(#[trigger] read.labs@[i], anchors[i])
            && spec_lab_bounded(read.labs@[i])
    &&& forall|i: int|
        0 <= i < anchors.len() ==> (#[trigger] read.lums@[i]) as int == spec_luminance(anchors[i])
            && read.lums@[i] <= 100_000_000
    &&& read.surfaces.0 as int == spec_luminance(theme.background) && read.surfaces.0 <= 100_000_000
    &&& read.surfaces.1 as int == spec_luminance(theme.surface) && read.surfaces.1 <= 100_000_000
    &&& read.surfaces.2 as int == spec_luminance(theme.surface_raised) && read.surfaces.2
        <= 100_000_000
    &&& read.surfaces.3 as int == spec_luminance(theme.overlay) && read.surfaces.3 <= 100_000_000
}

/// The colours of the grid that may be added (PX-4), in grid order, each
/// with its Oklab and the square of its distance to the nearest colour of
/// the palette so far.
struct Candidates {
    /// The places in the grid.
    places: Vec<u32>,
    /// Their Oklab.
    labs: Vec<(i64, i64, i64)>,
    /// The square of each one's distance to the nearest colour of the
    /// palette so far.
    nearest: Vec<i64>,
}

/// Whether `found` lists, in grid order, exactly the places below `upto`
/// whose colours may be added.
spec fn spec_listed(
    found: Candidates,
    anchors: Seq<Rgb>,
    theme: ThemeColours,
    bounds: Expansion,
    upto: int,
) -> bool {
    &&& found.labs@.len() == found.places@.len()
    &&& found.nearest@.len() == found.places@.len()
    &&& forall|i: int|
        0 <= i < found.places@.len() ==> ((#[trigger] found.places@[i]) as int) < upto
            && spec_candidate(anchors, theme, bounds, spec_grid(found.places@[i] as int))
    &&& forall|i: int|
        0 <= i < found.places@.len() ==> spec_lab_is(
            #[trigger] found.labs@[i],
            spec_grid(found.places@[i] as int),
        ) && spec_lab_bounded(found.labs@[i])
    &&& forall|i: int, j: int|
        0 <= i < j < found.places@.len() ==> #[trigger] found.places@[i]
            < #[trigger] found.places@[j]
    &&& forall|m: int|
        0 <= m < upto && spec_candidate(anchors, theme, bounds, #[trigger] spec_grid(m)) ==> exists|
            i: int,
        |
            0 <= i < found.places@.len() && #[trigger] found.places@[i] == m
}

/// Whether each candidate's distance is to the nearest colour of `palette`.
spec fn spec_nearest_to(found: Candidates, palette: Seq<Rgb>) -> bool {
    forall|i: int|
        0 <= i < found.nearest@.len() ==> (#[trigger] found.nearest@[i]) as int == spec_nearest2(
            palette,
            spec_grid(found.places@[i] as int),
        )
}

/// PX-1. The cube root of `x`, rounded down, by halving the range.
fn cube_root(x: u64) -> (root: u64)
    requires
        x < 9_223_372_036_854_775_808,
    ensures
        spec_is_cube_root(x as int, root as int),
{
    let mut low: u64 = 0;
    let mut high: u64 = 2_097_152;
    while high - low > 1
        invariant
            low < high <= 2_097_152,
            low as int * low as int * low as int <= x as int,
            (x as int) < high as int * high as int * high as int,
        decreases high - low,
    {
        let mid = low + (high - low) / 2;
        proof {
            lemma_cube_le(mid as int, 2_097_152);
        }
        if mid * mid * mid <= x {
            low = mid;
        } else {
            high = mid;
        }
    }
    low
}

/// PX-1. The square root of `x`, rounded down, by halving the range.
fn square_root(x: i64) -> (root: i64)
    requires
        0 <= x < 70_368_744_177_664,
    ensures
        spec_is_square_root(x as int, root as int),
{
    let mut low: i64 = 0;
    let mut high: i64 = 8_388_608;
    while high - low > 1
        invariant
            0 <= low < high <= 8_388_608,
            low as int * low as int <= x as int,
            (x as int) < high as int * high as int,
        decreases high - low,
    {
        let mid = low + (high - low) / 2;
        proof {
            lemma_square_le(mid as int, 8_388_608);
        }
        if mid * mid <= x {
            low = mid;
        } else {
            high = mid;
        }
    }
    low
}

/// PX-1. A colour's cone responses, as `spec_lms` gives them.
fn lms(colour: Rgb) -> (lms: (u64, u64, u64))
    ensures
        lms.0 as int == spec_lms(colour).0,
        lms.1 as int == spec_lms(colour).1,
        lms.2 as int == spec_lms(colour).2,
        lms.0 <= 1_000_003_028_700_000_000,
        lms.1 <= 1_000_000_000_500_000_000,
        lms.2 <= 1_000_000_000_000_000_000,
{
    let r = u64::from(linear(colour.red));
    let g = u64::from(linear(colour.green));
    let b = u64::from(linear(colour.blue));
    (
        10_000 * (4_122_214_708 * r + 5_363_355_650 * g + 514_459_929 * b),
        10_000 * (2_119_034_982 * r + 6_806_995_457 * g + 1_073_969_566 * b),
        10_000 * (883_024_619 * r + 2_817_188_376 * g + 6_299_787_005 * b),
    )
}

/// PX-1. `pos - neg` divided by 10^10 and rounded to the nearest whole
/// number, as `spec_round` rounds it.
fn round_row(pos: u64, neg: u64) -> (value: i64)
    requires
        pos <= 25_000_000_000_000_000,
        neg <= 25_000_000_000_000_000,
    ensures
        value as int == spec_round(pos as int - neg as int, 10_000_000_000),
        -3_000_000 <= value <= 3_000_000,
{
    // Shifted by 10^7 units, so that the dividend is never negative.
    let shifted = pos + 100_000_005_000_000_000 - neg;
    let quotient = shifted / 10_000_000_000;
    proof {
        lemma_hoist_over_denominator(
            pos as int - neg as int + 5_000_000_000,
            10_000_000,
            10_000_000_000,
        );
    }
    match i64::try_from(quotient) {
        Ok(q) => q - 10_000_000,
        Err(_) => 0,
    }
}

/// PX-1. A colour's Oklab, as `spec_lab` gives it.
fn oklab(colour: Rgb) -> (lab: (i64, i64, i64))
    ensures
        spec_lab_is(lab, colour),
        spec_lab_bounded(lab),
{
    let cones = lms(colour);
    let l = cube_root(cones.0);
    let m = cube_root(cones.1);
    let s = cube_root(cones.2);
    proof {
        lemma_cube_root_is(cones.0 as int, l as int);
        lemma_cube_root_is(cones.1 as int, m as int);
        lemma_cube_root_is(cones.2 as int, s as int);
        lemma_cube_root_below(cones.0 as int, l as int);
        lemma_cube_root_below(cones.1 as int, m as int);
        lemma_cube_root_below(cones.2 as int, s as int);
    }
    (
        round_row(2_104_542_553 * l + 7_936_177_850 * m, 40_720_468 * s),
        round_row(19_779_984_951 * l + 4_505_937_099 * s, 24_285_922_050 * m),
        round_row(259_040_371 * l + 7_827_717_662 * m, 8_086_757_660 * s),
    )
}

/// PX-1. The chroma of an Oklab value, as `spec_chroma` computes it.
fn chroma_of(lab: (i64, i64, i64)) -> (chroma: i64)
    requires
        spec_lab_bounded(lab),
    ensures
        chroma as int == spec_square_root(lab.1 * lab.1 + lab.2 * lab.2),
        0 <= chroma <= 5_000_000,
{
    proof {
        lemma_square_bounded(lab.1 as int, 3_000_000);
        lemma_square_bounded(lab.2 as int, 3_000_000);
    }
    let sum = lab.1 * lab.1 + lab.2 * lab.2;
    let root = square_root(sum);
    proof {
        lemma_square_root_is(sum as int, root as int);
        if root > 5_000_000 {
            lemma_square_le(5_000_000, root as int);
        }
    }
    root
}

/// PX-1. A colour's Oklab lightness and chroma, in millionths, as
/// `spec_lightness` and `spec_chroma` give them. The identity colours read
/// them for a palette's points (UC-8).
pub(crate) fn lightness_and_chroma(colour: Rgb) -> (lc: (i64, i64))
    ensures
        lc.0 as int == spec_lightness(colour),
        lc.1 as int == spec_chroma(colour),
        -3_000_000 <= lc.0 <= 3_000_000,
        0 <= lc.1 <= 5_000_000,
{
    let lab = oklab(colour);
    (lab.0, chroma_of(lab))
}

/// PX-4. The colour at place `n` of the grid.
fn grid(n: u32) -> (colour: Rgb)
    requires
        n < 140_608,
    ensures
        colour == spec_grid(n as int),
{
    match (
        u8::try_from(5 * (n / 2_704)),
        u8::try_from(5 * (n / 52 % 52)),
        u8::try_from(5 * (n % 52)),
    ) {
        (Ok(red), Ok(green), Ok(blue)) => Rgb { red, green, blue },
        _ => Rgb { red: 0, green: 0, blue: 0 },
    }
}

/// PX-4. How far back round the wheel hue `to` lies from hue `from`.
fn back(from: u32, to: u32) -> (way: u32)
    requires
        from < 36_000,
        to < 36_000,
    ensures
        way as int == spec_back(from as int, to as int),
        way < 36_000,
{
    if from >= to {
        proof {
            lemma_fundamental_div_mod_converse(
                from as int - to as int,
                36_000,
                0,
                from as int - to as int,
            );
        }
        from - to
    } else {
        proof {
            lemma_fundamental_div_mod_converse(
                from as int - to as int,
                36_000,
                -1,
                from as int - to as int + 36_000,
            );
        }
        from + 36_000 - to
    }
}

/// PX-4. How far ahead round the wheel hue `to` lies from hue `from`.
#[expect(clippy::comparison_chain, reason = "vstd does not specify `Ord::cmp` on integers")]
fn ahead(from: u32, to: u32) -> (way: u32)
    requires
        from < 36_000,
        to < 36_000,
    ensures
        way as int == spec_ahead(from as int, to as int),
        1 <= way <= 36_000,
{
    if to > from {
        proof {
            lemma_fundamental_div_mod_converse(
                to as int - from as int,
                36_000,
                0,
                to as int - from as int,
            );
        }
        to - from
    } else if to == from {
        proof {
            lemma_fundamental_div_mod_converse(0, 36_000, 0, 0);
        }
        36_000
    } else {
        proof {
            lemma_fundamental_div_mod_converse(
                to as int - from as int,
                36_000,
                -1,
                to as int - from as int + 36_000,
            );
        }
        to + 36_000 - from
    }
}

/// The absolute value of `x`.
fn abs(x: i64) -> (y: i64)
    requires
        -4_000_000_000_000_000 <= x <= 4_000_000_000_000_000,
    ensures
        y as int == spec_abs(x as int),
{
    if x >= 0 {
        x
    } else {
        -x
    }
}

/// PX-4. Whether a lightness and a chroma at hue `hue` lie within the bands
/// around the curve of `points`, as `spec_within_band` says.
fn within_band(
    points: &[(u32, i64, i64)],
    hue: u32,
    lightness: i64,
    chroma: i64,
    bounds: Expansion,
) -> (ok: bool)
    requires
        points@.len() > 0,
        forall|i: int|
            0 <= i < points@.len() ==> (#[trigger] points@[i]).0 < 36_000 && -5_000_000
                <= points@[i].1 <= 5_000_000 && -5_000_000 <= points@[i].2 <= 5_000_000,
        hue < 36_000,
        -5_000_000 <= lightness <= 5_000_000,
        -5_000_000 <= chroma <= 5_000_000,
    ensures
        ok == spec_within_band(
            spec_points_of(points@),
            hue as int,
            lightness as int,
            chroma as int,
            bounds.lightness_band as int,
            bounds.chroma_band as int,
        ),
{
    let ghost pts = spec_points_of(points@);
    let mut before: usize = 0;
    let mut way_back = back(hue, points[0].0);
    let mut after: usize = 0;
    let mut way_ahead = ahead(hue, points[0].0);
    let mut j: usize = 1;
    while j < points.len()
        invariant
            pts == spec_points_of(points@),
            forall|i: int|
                0 <= i < points@.len() ==> (#[trigger] points@[i]).0 < 36_000 && -5_000_000
                    <= points@[i].1 <= 5_000_000 && -5_000_000 <= points@[i].2 <= 5_000_000,
            hue < 36_000,
            -5_000_000 <= lightness <= 5_000_000,
            -5_000_000 <= chroma <= 5_000_000,
            1 <= j <= points@.len(),
            before < j,
            after < j,
            way_back < 36_000,
            1 <= way_ahead <= 36_000,
            way_back as int == spec_back(hue as int, pts[before as int].0),
            way_ahead as int == spec_ahead(hue as int, pts[after as int].0),
            forall|i: int|
                0 <= i < j ==> way_back as int <= spec_back(hue as int, (#[trigger] pts[i]).0),
            forall|i: int|
                0 <= i < before ==> (way_back as int) < spec_back(
                    hue as int,
                    (#[trigger] pts[i]).0,
                ),
            forall|i: int|
                0 <= i < j ==> way_ahead as int <= spec_ahead(hue as int, (#[trigger] pts[i]).0),
            forall|i: int|
                0 <= i < after ==> (way_ahead as int) < spec_ahead(
                    hue as int,
                    (#[trigger] pts[i]).0,
                ),
        decreases points@.len() - j,
    {
        let b = back(hue, points[j].0);
        if b < way_back {
            before = j;
            way_back = b;
        }
        let a = ahead(hue, points[j].0);
        if a < way_ahead {
            after = j;
            way_ahead = a;
        }
        j += 1;
    }
    proof {
        assert(spec_is_before(pts, hue as int, before as int));
        assert(spec_is_after(pts, hue as int, after as int));
        lemma_band_from(
            pts,
            hue as int,
            before as int,
            after as int,
            lightness as int,
            chroma as int,
            bounds.lightness_band as int,
            bounds.chroma_band as int,
        );
    }
    let low = points[before];
    let high = points[after];
    let p = i64::from(way_back);
    let span = p + i64::from(way_ahead);
    proof {
        lemma_mul_abs_le(lightness as int, span as int, 5_000_000, 72_000);
        lemma_mul_abs_le(low.1 as int, span as int, 5_000_000, 72_000);
        lemma_mul_abs_le(high.1 as int - low.1 as int, p as int, 10_000_000, 36_000);
        lemma_mul_abs_le(chroma as int, span as int, 5_000_000, 72_000);
        lemma_mul_abs_le(low.2 as int, span as int, 5_000_000, 72_000);
        lemma_mul_abs_le(high.2 as int - low.2 as int, p as int, 10_000_000, 36_000);
        lemma_mul_le(bounds.lightness_band as int, span as int, 4_294_967_295, 72_000);
        lemma_mul_le(bounds.chroma_band as int, span as int, 4_294_967_295, 72_000);
    }
    let off_l = lightness * span - low.1 * span - p * (high.1 - low.1);
    let off_c = chroma * span - low.2 * span - p * (high.2 - low.2);
    abs(off_l) <= i64::from(bounds.lightness_band) * span && abs(off_c) <= i64::from(
        bounds.chroma_band,
    ) * span
}

/// PX-4. Whether `colour` has at least the contrast `anchor` has on
/// `surface`, as `spec_as_contrasting` says, from the three luminances.
fn as_contrasting(
    Ghost(colour): Ghost<Rgb>,
    colour_lum: u64,
    Ghost(anchor): Ghost<Rgb>,
    anchor_lum: u64,
    Ghost(surface): Ghost<Rgb>,
    surface_lum: u64,
) -> (ok: bool)
    requires
        colour_lum as int == spec_luminance(colour),
        anchor_lum as int == spec_luminance(anchor),
        surface_lum as int == spec_luminance(surface),
        colour_lum <= 100_000_000,
        anchor_lum <= 100_000_000,
        surface_lum <= 100_000_000,
    ensures
        ok == spec_as_contrasting(colour, anchor, surface),
{
    let c = colour_lum + 5_000_000;
    let a = anchor_lum + 5_000_000;
    let s = surface_lum + 5_000_000;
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
    proof {
        lemma_mul_le(c_light as int, a_dark as int, 105_000_000, 105_000_000);
        lemma_mul_le(a_light as int, c_dark as int, 105_000_000, 105_000_000);
    }
    c_light * a_dark >= a_light * c_dark
}

/// PX-4. Whether `colour` has on `surface` at least the contrast of the
/// anchor with the least there, as `spec_above_floor_on` says.
fn above_floor_on(
    anchors: &[Rgb],
    lums: &[u64],
    Ghost(colour): Ghost<Rgb>,
    colour_lum: u64,
    Ghost(surface): Ghost<Rgb>,
    surface_lum: u64,
) -> (ok: bool)
    requires
        lums@.len() == anchors@.len(),
        forall|i: int|
            0 <= i < anchors@.len() ==> (#[trigger] lums@[i]) as int == spec_luminance(anchors@[i])
                && lums@[i] <= 100_000_000,
        colour_lum as int == spec_luminance(colour),
        surface_lum as int == spec_luminance(surface),
        colour_lum <= 100_000_000,
        surface_lum <= 100_000_000,
    ensures
        ok == spec_above_floor_on(anchors@, colour, surface),
{
    let mut i: usize = 0;
    while i < anchors.len()
        invariant
            i <= anchors@.len(),
            lums@.len() == anchors@.len(),
            forall|k: int|
                0 <= k < anchors@.len() ==> (#[trigger] lums@[k]) as int == spec_luminance(
                    anchors@[k],
                ) && lums@[k] <= 100_000_000,
            colour_lum as int == spec_luminance(colour),
            surface_lum as int == spec_luminance(surface),
            colour_lum <= 100_000_000,
            surface_lum <= 100_000_000,
            forall|k: int|
                0 <= k < i ==> !spec_as_contrasting(colour, #[trigger] anchors@[k], surface),
        decreases anchors@.len() - i,
    {
        if as_contrasting(
            Ghost(colour),
            colour_lum,
            Ghost(anchors@[i as int]),
            lums[i],
            Ghost(surface),
            surface_lum,
        ) {
            return true;
        }
        i += 1;
    }
    false
}

/// PX-4. Reads the anchors' points, Oklab and luminances and the surfaces'
/// luminances.
fn read_anchors(anchors: &[Rgb], theme: &ThemeColours) -> (read: AnchorsRead)
    ensures
        spec_read(read, anchors@, *theme),
{
    let mut points: Vec<(u32, i64, i64)> = Vec::new();
    let mut labs: Vec<(i64, i64, i64)> = Vec::new();
    let mut lums: Vec<u64> = Vec::new();
    let mut i: usize = 0;
    while i < anchors.len()
        invariant
            i <= anchors@.len(),
            points@.len() == i,
            labs@.len() == i,
            lums@.len() == i,
            forall|k: int|
                0 <= k < i ==> (#[trigger] points@[k]).0 as int == spec_hue(anchors@[k])
                    && points@[k].0 < 36_000 && points@[k].1 as int == spec_lightness(anchors@[k])
                    && points@[k].2 as int == spec_chroma(anchors@[k]) && -5_000_000 <= points@[k].1
                    <= 5_000_000 && -5_000_000 <= points@[k].2 <= 5_000_000,
            forall|k: int|
                0 <= k < i ==> spec_lab_is(#[trigger] labs@[k], anchors@[k]) && spec_lab_bounded(
                    labs@[k],
                ),
            forall|k: int|
                0 <= k < i ==> (#[trigger] lums@[k]) as int == spec_luminance(anchors@[k])
                    && lums@[k] <= 100_000_000,
        decreases anchors@.len() - i,
    {
        let colour = anchors[i];
        let lab = oklab(colour);
        let chroma = chroma_of(lab);
        points.push((hue_of(colour), lab.0, chroma));
        labs.push(lab);
        lums.push(luminance(colour));
        i += 1;
    }
    AnchorsRead {
        points,
        labs,
        lums,
        surfaces: (
            luminance(theme.background),
            luminance(theme.surface),
            luminance(theme.surface_raised),
            luminance(theme.overlay),
        ),
    }
}

/// PX-4. Whether `colour` may be added, as `spec_candidate` says.
fn is_candidate(
    read: &AnchorsRead,
    anchors: &[Rgb],
    Ghost(theme): Ghost<ThemeColours>,
    bounds: Expansion,
    colour: Rgb,
    lab: (i64, i64, i64),
    chroma: i64,
) -> (ok: bool)
    requires
        spec_read(*read, anchors@, theme),
        anchors@.len() > 0,
        spec_lab_is(lab, colour),
        spec_lab_bounded(lab),
        chroma as int == spec_chroma(colour),
        0 <= chroma <= 5_000_000,
    ensures
        ok == spec_candidate(anchors@, theme, bounds, colour),
{
    if chroma < 30_000 {
        return false;
    }
    let hue = hue_of(colour);
    proof {
        assert(spec_points_of(read.points@) =~= spec_anchor_points(anchors@));
    }
    if !within_band(read.points.as_slice(), hue, lab.0, chroma, bounds) {
        return false;
    }
    let lum = luminance(colour);
    let ok = above_floor_on(
        anchors,
        read.lums.as_slice(),
        Ghost(colour),
        lum,
        Ghost(theme.background),
        read.surfaces.0,
    ) && above_floor_on(
        anchors,
        read.lums.as_slice(),
        Ghost(colour),
        lum,
        Ghost(theme.surface),
        read.surfaces.1,
    ) && above_floor_on(
        anchors,
        read.lums.as_slice(),
        Ghost(colour),
        lum,
        Ghost(theme.surface_raised),
        read.surfaces.2,
    ) && above_floor_on(
        anchors,
        read.lums.as_slice(),
        Ghost(colour),
        lum,
        Ghost(theme.overlay),
        read.surfaces.3,
    );
    proof {
        let surfaces = spec_surfaces(theme);
        assert(surfaces[0] == theme.background);
        assert(surfaces[1] == theme.surface);
        assert(surfaces[2] == theme.surface_raised);
        assert(surfaces[3] == theme.overlay);
        if ok {
            assert forall|s: int| 0 <= s < 4 implies spec_above_floor_on(
                anchors@,
                colour,
                #[trigger] surfaces[s],
            ) by {
                if s == 0 {
                } else if s == 1 {
                } else if s == 2 {
                } else {
                }
            }
        }
    }
    ok
}

/// PX-5. The square of the distance of two Oklab values.
fn distance2(one: (i64, i64, i64), other: (i64, i64, i64)) -> (d: i64)
    requires
        spec_lab_bounded(one),
        spec_lab_bounded(other),
    ensures
        d as int == spec_lab_distance2(one, other),
        0 <= d,
{
    let dl = one.0 - other.0;
    let da = one.1 - other.1;
    let db = one.2 - other.2;
    proof {
        lemma_square_bounded(dl as int, 6_000_000);
        lemma_square_bounded(da as int, 6_000_000);
        lemma_square_bounded(db as int, 6_000_000);
    }
    dl * dl + da * da + db * db
}

/// PX-6. The square of the distance from `colour`, whose Oklab is `lab`,
/// to the nearest of `colours`, whose Oklab are `labs`.
fn nearest_to(
    colours: &[Rgb],
    labs: &[(i64, i64, i64)],
    Ghost(colour): Ghost<Rgb>,
    lab: (i64, i64, i64),
) -> (d: i64)
    requires
        colours@.len() > 0,
        labs@.len() == colours@.len(),
        forall|i: int|
            0 <= i < colours@.len() ==> spec_lab_is(#[trigger] labs@[i], colours@[i])
                && spec_lab_bounded(labs@[i]),
        spec_lab_is(lab, colour),
        spec_lab_bounded(lab),
    ensures
        d as int == spec_nearest2(colours@, colour),
{
    let mut d = distance2(labs[0], lab);
    proof {
        lemma_distance_of_labs(labs@[0], colours@[0], lab, colour);
        lemma_nearest_push(colours@.take(0), colours@[0], colour);
        assert(colours@.take(0).push(colours@[0]) =~= colours@.take(1));
    }
    let mut i: usize = 1;
    while i < colours.len()
        invariant
            1 <= i <= colours@.len(),
            labs@.len() == colours@.len(),
            forall|k: int|
                0 <= k < colours@.len() ==> spec_lab_is(#[trigger] labs@[k], colours@[k])
                    && spec_lab_bounded(labs@[k]),
            spec_lab_is(lab, colour),
            spec_lab_bounded(lab),
            d as int == spec_nearest2(colours@.take(i as int), colour),
        decreases colours@.len() - i,
    {
        let next = distance2(labs[i], lab);
        proof {
            lemma_distance_of_labs(labs@[i as int], colours@[i as int], lab, colour);
            lemma_nearest_push(colours@.take(i as int), colours@[i as int], colour);
            assert(colours@.take(i as int).push(colours@[i as int]) =~= colours@.take(i + 1));
        }
        if next < d {
            d = next;
        }
        i += 1;
    }
    proof {
        assert(colours@.take(colours@.len() as int) =~= colours@);
    }
    d
}

/// PX-4, PX-6. The colours of the grid that may be added, each with its
/// distance to the nearest anchor.
fn candidates(
    read: &AnchorsRead,
    anchors: &[Rgb],
    Ghost(theme): Ghost<ThemeColours>,
    bounds: Expansion,
) -> (found: Candidates)
    requires
        spec_read(*read, anchors@, theme),
        anchors@.len() > 0,
    ensures
        spec_listed(found, anchors@, theme, bounds, spec_grid_len()),
        spec_nearest_to(found, anchors@),
{
    let mut found = Candidates { places: Vec::new(), labs: Vec::new(), nearest: Vec::new() };
    let mut n: u32 = 0;
    while n < 140_608
        invariant
            spec_read(*read, anchors@, theme),
            anchors@.len() > 0,
            n <= 140_608,
            spec_listed(found, anchors@, theme, bounds, n as int),
            spec_nearest_to(found, anchors@),
        decreases 140_608 - n,
    {
        let colour = grid(n);
        let lab = oklab(colour);
        let chroma = chroma_of(lab);
        if is_candidate(read, anchors, Ghost(theme), bounds, colour, lab, chroma) {
            let near = nearest_to(anchors, read.labs.as_slice(), Ghost(colour), lab);
            let ghost old = found.places@;
            found.places.push(n);
            found.labs.push(lab);
            found.nearest.push(near);
            proof {
                assert forall|m: int|
                    0 <= m < n + 1 && spec_candidate(
                        anchors@,
                        theme,
                        bounds,
                        #[trigger] spec_grid(m),
                    ) implies exists|i: int|
                    0 <= i < found.places@.len() && #[trigger] found.places@[i] == m by {
                    if m == n {
                        assert(found.places@[old.len() as int] == m);
                    } else {
                        let i = choose|i: int| 0 <= i < old.len() && #[trigger] old[i] == m;
                        assert(found.places@[i] == m);
                    }
                }
            }
        } else {
            proof {
                assert forall|m: int|
                    0 <= m < n + 1 && spec_candidate(
                        anchors@,
                        theme,
                        bounds,
                        #[trigger] spec_grid(m),
                    ) implies exists|i: int|
                    0 <= i < found.places@.len() && #[trigger] found.places@[i] == m by {
                    assert(m != n);
                }
            }
        }
        n += 1;
    }
    found
}

/// PX-6. The first place of the most of `nearest`.
fn farthest(nearest: &[i64]) -> (best: usize)
    requires
        nearest@.len() > 0,
    ensures
        best < nearest@.len(),
        forall|i: int| 0 <= i < nearest@.len() ==> #[trigger] nearest@[i] <= nearest@[best as int],
        forall|i: int| 0 <= i < best ==> #[trigger] nearest@[i] < nearest@[best as int],
{
    let mut best: usize = 0;
    let mut i: usize = 1;
    while i < nearest.len()
        invariant
            1 <= i <= nearest@.len(),
            best < i,
            forall|k: int| 0 <= k < i ==> #[trigger] nearest@[k] <= nearest@[best as int],
            forall|k: int| 0 <= k < best ==> #[trigger] nearest@[k] < nearest@[best as int],
        decreases nearest@.len() - i,
    {
        if nearest[i] > nearest[best] {
            best = i;
        }
        i += 1;
    }
    best
}

/// PX-6. Each distance of `nearest` with the colour whose Oklab is `lab`
/// added: the nearer of the two.
fn updated(nearest: &[i64], labs: &[(i64, i64, i64)], lab: (i64, i64, i64)) -> (next: Vec<i64>)
    requires
        labs@.len() == nearest@.len(),
        forall|i: int| 0 <= i < labs@.len() ==> spec_lab_bounded(#[trigger] labs@[i]),
        spec_lab_bounded(lab),
    ensures
        next@.len() == nearest@.len(),
        forall|i: int|
            0 <= i < next@.len() ==> (#[trigger] next@[i]) as int == if nearest@[i] as int
                <= spec_lab_distance2(lab, labs@[i]) {
                nearest@[i] as int
            } else {
                spec_lab_distance2(lab, labs@[i])
            },
{
    let mut next: Vec<i64> = Vec::new();
    let mut i: usize = 0;
    while i < nearest.len()
        invariant
            i <= nearest@.len(),
            labs@.len() == nearest@.len(),
            forall|k: int| 0 <= k < labs@.len() ==> spec_lab_bounded(#[trigger] labs@[k]),
            spec_lab_bounded(lab),
            next@.len() == i,
            forall|k: int|
                0 <= k < i ==> (#[trigger] next@[k]) as int == if nearest@[k] as int
                    <= spec_lab_distance2(lab, labs@[k]) {
                    nearest@[k] as int
                } else {
                    spec_lab_distance2(lab, labs@[k])
                },
        decreases nearest@.len() - i,
    {
        let d = distance2(lab, labs[i]);
        if d < nearest[i] {
            next.push(d);
        } else {
            next.push(nearest[i]);
        }
        i += 1;
    }
    next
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
    let mut out: Vec<Rgb> = Vec::new();
    let mut i: usize = 0;
    while i < anchors.len()
        invariant
            i <= anchors@.len(),
            out@ == anchors@.subrange(0, i as int),
        decreases anchors@.len() - i,
    {
        out.push(anchors[i]);
        i += 1;
    }
    proof {
        assert(out@ =~= anchors@);
    }
    if !(bounds.allowed && on) || anchors.is_empty() || anchors.len() >= 512 {
        proof {
            lemma_expansion_says(anchors@, *theme, bounds, on, out@);
        }
        return out;
    }
    let read = read_anchors(anchors, theme);
    let mut found = candidates(&read, anchors, Ghost(*theme), bounds);
    let gap2: i128 = if bounds.gap == 0 {
        1
    } else {
        proof {
            lemma_mul_le(bounds.gap as int, bounds.gap as int, 4_294_967_295, 4_294_967_295);
        }
        i128::from(bounds.gap) * i128::from(bounds.gap)
    };
    proof {
        assert(out@.subrange(0, anchors@.len() as int) =~= anchors@);
    }
    let mut going = true;
    while going && out.len() < 512
        invariant
            0 < anchors@.len() < 512,
            bounds.allowed && on,
            anchors@.len() <= out@.len() <= 512,
            out@.subrange(0, anchors@.len() as int) == anchors@,
            forall|k: int|
                anchors@.len() <= k < out@.len() ==> #[trigger] spec_added_by_pick(
                    anchors@,
                    *theme,
                    bounds,
                    out@,
                    k,
                ),
            spec_listed(found, anchors@, *theme, bounds, spec_grid_len()),
            spec_nearest_to(found, out@),
            gap2 as int == spec_gap2(bounds),
            !going ==> forall|m: int|
                0 <= m < spec_grid_len() && spec_candidate(
                    anchors@,
                    *theme,
                    bounds,
                    #[trigger] spec_grid(m),
                ) ==> spec_nearest2(out@, spec_grid(m)) < spec_gap2(bounds),
        decreases
                2 * (512 - out@.len()) + if going {
                    1int
                } else {
                    0int
                },
    {
        if found.places.is_empty() {
            going = false;
        } else {
            let best = farthest(found.nearest.as_slice());
            if i128::from(found.nearest[best]) < gap2 {
                going = false;
                proof {
                    lemma_none_far(anchors@, *theme, bounds, out@, found, best as int);
                }
            } else {
                let n = found.places[best];
                let colour = grid(n);
                let lab = found.labs[best];
                proof {
                    lemma_pick(anchors@, *theme, bounds, out@, found, best as int);
                }
                let ghost before = out@;
                out.push(colour);
                let ghost old_nearest = found.nearest@;
                found.nearest = updated(found.nearest.as_slice(), found.labs.as_slice(), lab);
                proof {
                    lemma_picks_grow(anchors@, *theme, bounds, before, n as int);
                    assert forall|j: int| 0 <= j < found.nearest@.len() implies (
                    #[trigger] found.nearest@[j]) as int == spec_nearest2(
                        out@,
                        spec_grid(found.places@[j] as int),
                    ) by {
                        let x = spec_grid(found.places@[j] as int);
                        assert(old_nearest[j] as int == spec_nearest2(before, x));
                        lemma_nearest_push(before, colour, x);
                        lemma_distance_of_labs(lab, colour, found.labs@[j], x);
                    }
                    assert(out@.subrange(0, anchors@.len() as int) =~= before.subrange(
                        0,
                        anchors@.len() as int,
                    ));
                }
            }
        }
    }
    proof {
        lemma_expansion_says(anchors@, *theme, bounds, on, out@);
    }
    out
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
    assert(spec_is_cube_root(0, 0)) by (compute_only);
    assert(spec_is_cube_root(7, 1)) by (compute_only);
    assert(spec_is_cube_root(8, 2)) by (compute_only);
    assert(spec_is_cube_root(26, 2)) by (compute_only);
    assert(spec_is_cube_root(27, 3)) by (compute_only);
    assert(spec_is_cube_root(1_000_000_000_000_000_000, 1_000_000)) by (compute_only);
    assert(spec_is_cube_root(999_999_999_999_999_999, 999_999)) by (compute_only);
    assert(spec_is_square_root(0, 0)) by (compute_only);
    assert(spec_is_square_root(15, 3)) by (compute_only);
    assert(spec_is_square_root(16, 4)) by (compute_only);
    assert(spec_is_square_root(1_000_000_000_000, 1_000_000)) by (compute_only);
    lemma_cube_root_is(0, 0);
    lemma_cube_root_is(7, 1);
    lemma_cube_root_is(8, 2);
    lemma_cube_root_is(26, 2);
    lemma_cube_root_is(27, 3);
    lemma_cube_root_is(1_000_000_000_000_000_000, 1_000_000);
    lemma_cube_root_is(999_999_999_999_999_999, 999_999);
    lemma_square_root_is(0, 0);
    lemma_square_root_is(15, 3);
    lemma_square_root_is(16, 4);
    lemma_square_root_is(1_000_000_000_000, 1_000_000);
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
    crate::rich_text::lemma_hs7_linear_in_values(0);
    lemma_lab_from_roots(Rgb { red: 128, green: 128, blue: 128 }, 599_907, 599_907, 599_907);
    lemma_lab_from_roots(Rgb { red: 200, green: 100, blue: 50 }, 675_382, 596_781, 474_732);
    lemma_lab_from_roots(Rgb { red: 30, green: 60, blue: 90 }, 326_666, 354_362, 427_750);
    lemma_lab_from_roots(Rgb { red: 0, green: 0, blue: 0 }, 0, 0, 0);
    lemma_lab_from_roots(Rgb { red: 255, green: 255, blue: 255 }, 1_000_001, 1_000_000, 1_000_000);
    lemma_lab_from_roots(Rgb { red: 255, green: 0, blue: 0 }, 744_235, 596_182, 445_305);
    lemma_lab_from_roots(Rgb { red: 0, green: 255, blue: 0 }, 812_479, 879_667, 655_549);
    lemma_lab_from_roots(Rgb { red: 0, green: 0, blue: 255 }, 371_920, 475_332, 857_252);
    lemma_square_root_is(0, 0);
}

/// PX-1, in values, for the identity colours (UC-10): the Oklab lightness
/// and chroma of red, (0.627955, 0.257683), and of the dull olive (128, 112,
/// 64), (0.548843, 0.069327).
pub proof fn lemma_px1_red_and_olive()
    ensures
        spec_lightness(Rgb { red: 255, green: 0, blue: 0 }) == 627_955,
        spec_chroma(Rgb { red: 255, green: 0, blue: 0 }) == 257_683,
        spec_lightness(Rgb { red: 128, green: 112, blue: 64 }) == 548_843,
        spec_chroma(Rgb { red: 128, green: 112, blue: 64 }) == 69_327,
{
    lemma_red_in_values();
    lemma_olive_in_values();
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
    lemma_band_cases_across();
    lemma_band_cases_at_anchors();
    lemma_band_cases_one_and_twin();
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
    crate::theme::lemma_bc1_what_a_contrast_is(anchor, surface, need);
    crate::theme::lemma_bc1_what_a_contrast_is(colour, surface, need);
    crate::rich_text::lemma_hs7_luminance_lies_between_black_and_white(colour);
    crate::rich_text::lemma_hs7_luminance_lies_between_black_and_white(anchor);
    crate::rich_text::lemma_hs7_luminance_lies_between_black_and_white(surface);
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
    assert(c_light * a_dark >= a_light * c_dark);
    match need {
        Need::Text => {
            assert(2 * a_light >= 9 * a_dark);
            assert(2 * c_light >= 9 * c_dark) by (nonlinear_arith)
                requires
                    c_light * a_dark >= a_light * c_dark,
                    2 * a_light >= 9 * a_dark,
                    a_dark > 0,
                    c_dark > 0,
            ;
        },
        Need::NonText => {
            assert(a_light >= 3 * a_dark);
            assert(c_light >= 3 * c_dark) by (nonlinear_arith)
                requires
                    c_light * a_dark >= a_light * c_dark,
                    a_light >= 3 * a_dark,
                    a_dark > 0,
                    c_dark > 0,
            ;
        },
    }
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
    let black = Rgb { red: 0, green: 0, blue: 0 };
    let white = Rgb { red: 255, green: 255, blue: 255 };
    let grey = Rgb { red: 128, green: 128, blue: 128 };
    crate::rich_text::lemma_hs7_linear_in_values(0);
    crate::rich_text::lemma_hs7_luminance_lies_between_black_and_white(grey);
    let both = seq![black, white];
    assert(both[1] == white);
    lemma_as_contrasting_of(grey, white, white);
    assert(spec_contrast_of(21_590_000, 100_000_000, 100_000_000)) by (compute_only);
    assert(spec_as_contrasting(grey, white, white));
    lemma_as_contrasting_of(grey, black, white);
    assert(!spec_contrast_of(21_590_000, 0, 100_000_000)) by (compute_only);
    assert(!spec_as_contrasting(grey, black, white));
    let alone = seq![black];
    assert(alone[0] == black);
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
    crate::rich_text::lemma_hs7_luminance_lies_between_black_and_white(colour);
}

/// Squares grow with their roots, from 0.
proof fn lemma_square_le(a: int, b: int)
    requires
        0 <= a <= b,
    ensures
        a * a <= b * b,
{
    assert(a * a <= b * b) by (nonlinear_arith)
        requires
            0 <= a <= b,
    ;
}

/// Cubes grow with their roots, from 0.
proof fn lemma_cube_le(a: int, b: int)
    requires
        0 <= a <= b,
    ensures
        a * a <= b * b,
        a * a * a <= b * b * b,
{
    lemma_square_le(a, b);
    assert(a * a * a <= b * b * b) by (nonlinear_arith)
        requires
            0 <= a <= b,
            0 <= a * a <= b * b,
    ;
}

/// The square of a number within `b` of 0 is at most `b` squared.
proof fn lemma_square_bounded(x: int, b: int)
    requires
        -b <= x <= b,
    ensures
        0 <= x * x <= b * b,
{
    assert(0 <= x * x <= b * b) by (nonlinear_arith)
        requires
            -b <= x <= b,
    ;
}

/// A product of two bounded whole numbers is bounded.
proof fn lemma_mul_le(x: int, y: int, bx: int, by: int)
    requires
        0 <= x <= bx,
        0 <= y <= by,
    ensures
        0 <= x * y <= bx * by,
{
    assert(0 <= x * y <= bx * by) by (nonlinear_arith)
        requires
            0 <= x <= bx,
            0 <= y <= by,
    ;
}

/// A product of a bounded number and a bounded whole number is bounded,
/// either way round.
proof fn lemma_mul_abs_le(x: int, y: int, bx: int, by: int)
    requires
        -bx <= x <= bx,
        0 <= y <= by,
    ensures
        -(bx * by) <= x * y <= bx * by,
        -(bx * by) <= y * x <= bx * by,
{
    assert(-(bx * by) <= x * y <= bx * by) by (nonlinear_arith)
        requires
            -bx <= x <= bx,
            0 <= y <= by,
    ;
    assert(x * y == y * x) by (nonlinear_arith);
}

/// PX-1. The cube root is the one number that `spec_is_cube_root` holds of.
proof fn lemma_cube_root_is(x: int, root: int)
    requires
        spec_is_cube_root(x, root),
    ensures
        spec_cube_root(x) == root,
{
    let other = spec_cube_root(x);
    assert(spec_is_cube_root(x, other));
    if other < root {
        lemma_cube_le(other + 1, root);
    }
    if root < other {
        lemma_cube_le(root + 1, other);
    }
}

/// PX-1. The square root is the one number that `spec_is_square_root`
/// holds of.
proof fn lemma_square_root_is(x: int, root: int)
    requires
        spec_is_square_root(x, root),
    ensures
        spec_square_root(x) == root,
{
    let other = spec_square_root(x);
    assert(spec_is_square_root(x, other));
    if other < root {
        lemma_square_le(other + 1, root);
    }
    if root < other {
        lemma_square_le(root + 1, other);
    }
}

/// PX-1. The cube roots of cone responses are at most 1,000,001.
proof fn lemma_cube_root_below(x: int, root: int)
    requires
        spec_is_cube_root(x, root),
        x <= 1_000_003_028_700_000_000,
    ensures
        root <= 1_000_001,
{
    if root > 1_000_001 {
        lemma_cube_le(1_000_002, root);
    }
}

/// PX-1. A colour's Oklab from the cube roots of its cone responses.
proof fn lemma_lab_from_roots(colour: Rgb, l: int, m: int, s: int)
    requires
        spec_is_cube_root(spec_lms(colour).0, l),
        spec_is_cube_root(spec_lms(colour).1, m),
        spec_is_cube_root(spec_lms(colour).2, s),
    ensures
        spec_lab(colour) == (
            spec_round(2_104_542_553 * l + 7_936_177_850 * m - 40_720_468 * s, 10_000_000_000),
            spec_round(19_779_984_951 * l - 24_285_922_050 * m + 4_505_937_099 * s, 10_000_000_000),
            spec_round(259_040_371 * l + 7_827_717_662 * m - 8_086_757_660 * s, 10_000_000_000),
        ),
{
    lemma_cube_root_is(spec_lms(colour).0, l);
    lemma_cube_root_is(spec_lms(colour).1, m);
    lemma_cube_root_is(spec_lms(colour).2, s);
}

/// PX-5. The distance of two colours is that of their Oklab values.
proof fn lemma_distance_of_labs(
    one_lab: (i64, i64, i64),
    one: Rgb,
    other_lab: (i64, i64, i64),
    other: Rgb,
)
    requires
        spec_lab_is(one_lab, one),
        spec_lab_is(other_lab, other),
    ensures
        spec_lab_distance2(one_lab, other_lab) == spec_distance2(one, other),
{
}

/// PX-4. Only one anchor point is the one at or before a hue.
proof fn lemma_before_unique(points: Seq<(int, int, int)>, h: int, i: int)
    requires
        spec_is_before(points, h, i),
    ensures
        forall|j: int| #[trigger] spec_is_before(points, h, j) ==> j == i,
{
    assert forall|j: int| #[trigger] spec_is_before(points, h, j) implies j == i by {
        assert(spec_back(h, points[i].0) <= spec_back(h, points[j].0));
        assert(spec_back(h, points[j].0) <= spec_back(h, points[i].0));
        if j < i {
            assert(spec_back(h, points[i].0) < spec_back(h, points[j].0));
        }
        if i < j {
            assert(spec_back(h, points[j].0) < spec_back(h, points[i].0));
        }
    }
    let chosen = choose|j: int| spec_is_before(points, h, j);
    assert(spec_is_before(points, h, chosen));
}

/// PX-4. Only one anchor point is the one after a hue.
proof fn lemma_after_unique(points: Seq<(int, int, int)>, h: int, i: int)
    requires
        spec_is_after(points, h, i),
    ensures
        forall|j: int| #[trigger] spec_is_after(points, h, j) ==> j == i,
{
    assert forall|j: int| #[trigger] spec_is_after(points, h, j) implies j == i by {
        assert(spec_ahead(h, points[i].0) <= spec_ahead(h, points[j].0));
        assert(spec_ahead(h, points[j].0) <= spec_ahead(h, points[i].0));
        if j < i {
            assert(spec_ahead(h, points[i].0) < spec_ahead(h, points[j].0));
        }
        if i < j {
            assert(spec_ahead(h, points[j].0) < spec_ahead(h, points[i].0));
        }
    }
    let chosen = choose|j: int| spec_is_after(points, h, j);
    assert(spec_is_after(points, h, chosen));
}

/// PX-4. The band of `points` at hue `h`, from the points at or before it
/// and after it.
proof fn lemma_band_from(
    points: Seq<(int, int, int)>,
    h: int,
    before: int,
    after: int,
    lightness: int,
    chroma: int,
    lightness_band: int,
    chroma_band: int,
)
    requires
        spec_is_before(points, h, before),
        spec_is_after(points, h, after),
    ensures
        spec_within_band(points, h, lightness, chroma, lightness_band, chroma_band) == ({
            let a = points[before];
            let b = points[after];
            let p = spec_back(h, a.0);
            let span = p + spec_ahead(h, b.0);
            &&& spec_abs(lightness * span - a.1 * span - p * (b.1 - a.1)) <= lightness_band * span
            &&& spec_abs(chroma * span - a.2 * span - p * (b.2 - a.2)) <= chroma_band * span
        }),
{
    lemma_before_unique(points, h, before);
    lemma_after_unique(points, h, after);
    let i = choose|i: int| spec_is_before(points, h, i);
    let j = choose|i: int| spec_is_after(points, h, i);
    assert(spec_is_before(points, h, i));
    assert(spec_is_after(points, h, j));
}

/// PX-6. The nearest distance to colours with one more added.
proof fn lemma_nearest_push(colours: Seq<Rgb>, colour: Rgb, x: Rgb)
    ensures
        spec_nearest2(colours.push(colour), x) == if colours.len() == 0 {
            spec_distance2(colour, x)
        } else if spec_nearest2(colours, x) <= spec_distance2(colour, x) {
            spec_nearest2(colours, x)
        } else {
            spec_distance2(colour, x)
        },
{
    assert(colours.push(colour).drop_last() =~= colours);
    assert(colours.push(colour).last() == colour);
}

/// PX-5. No colour of a palette is nearer than the nearest.
proof fn lemma_nearest_le(colours: Seq<Rgb>, x: Rgb, i: int)
    requires
        0 <= i < colours.len(),
    ensures
        spec_nearest2(colours, x) <= spec_distance2(colours[i], x),
    decreases colours.len(),
{
    if colours.len() > 1 && i < colours.len() - 1 {
        lemma_nearest_le(colours.drop_last(), x, i);
        assert(colours.drop_last()[i] == colours[i]);
    }
}

/// PX-7. The nearest distance is the distance to one of the colours.
proof fn lemma_nearest_attained(colours: Seq<Rgb>, x: Rgb)
    requires
        colours.len() > 0,
    ensures
        exists|i: int|
            0 <= i < colours.len() && spec_nearest2(colours, x) == spec_distance2(
                #[trigger] colours[i],
                x,
            ),
    decreases colours.len(),
{
    let last = colours.len() - 1;
    assert(colours[last] == colours.last());
    if colours.len() > 1 {
        let rest = colours.drop_last();
        lemma_nearest_attained(rest, x);
        if spec_nearest2(rest, x) <= spec_distance2(colours.last(), x) {
            let i = choose|i: int|
                0 <= i < rest.len() && spec_nearest2(rest, x) == spec_distance2(
                    #[trigger] rest[i],
                    x,
                );
            assert(colours[i] == rest[i]);
        }
    }
}

/// PX-6. A nearest distance does not grow as the palette grows.
proof fn lemma_nearest_shrinks(colours: Seq<Rgb>, colour: Rgb, x: Rgb)
    requires
        colours.len() > 0,
    ensures
        spec_nearest2(colours.push(colour), x) <= spec_nearest2(colours, x),
{
    lemma_nearest_push(colours, colour, x);
}

/// PX-4. Every colour of the grid has channels that are multiples of 5.
proof fn lemma_grid_steps(n: int)
    requires
        0 <= n < spec_grid_len(),
    ensures
        spec_grid(n).red % 5 == 0,
        spec_grid(n).green % 5 == 0,
        spec_grid(n).blue % 5 == 0,
{
    let r = n / 2_704;
    let g = n / 52 % 52;
    let b = n % 52;
    assert(0 <= r < 52);
    assert(0 <= g < 52);
    assert(0 <= b < 52);
    assert(spec_grid(n).red == 5 * r);
    assert(spec_grid(n).green == 5 * g);
    assert(spec_grid(n).blue == 5 * b);
    lemma_fundamental_div_mod_converse(5 * r, 5, r, 0);
    lemma_fundamental_div_mod_converse(5 * g, 5, g, 0);
    lemma_fundamental_div_mod_converse(5 * b, 5, b, 0);
}

/// PX-6. The candidate with the farthest nearest colour, the first of those
/// as far, is the pick after the palette so far, if it is the gap away.
proof fn lemma_pick(
    anchors: Seq<Rgb>,
    theme: ThemeColours,
    bounds: Expansion,
    before: Seq<Rgb>,
    found: Candidates,
    best: int,
)
    requires
        spec_listed(found, anchors, theme, bounds, spec_grid_len()),
        spec_nearest_to(found, before),
        0 <= best < found.nearest@.len(),
        forall|i: int|
            0 <= i < found.nearest@.len() ==> #[trigger] found.nearest@[i] <= found.nearest@[best],
        forall|i: int| 0 <= i < best ==> #[trigger] found.nearest@[i] < found.nearest@[best],
        found.nearest@[best] >= spec_gap2(bounds),
    ensures
        spec_is_pick(anchors, theme, bounds, before, found.places@[best] as int),
{
    let n = found.places@[best] as int;
    assert(found.nearest@[best] as int == spec_nearest2(before, spec_grid(n)));
    assert forall|m: int|
        0 <= m < spec_grid_len() && spec_candidate(
            anchors,
            theme,
            bounds,
            #[trigger] spec_grid(m),
        ) implies spec_nearest2(before, spec_grid(m)) <= spec_nearest2(before, spec_grid(n)) by {
        let i = choose|i: int| 0 <= i < found.places@.len() && #[trigger] found.places@[i] == m;
        assert(found.nearest@[i] as int == spec_nearest2(before, spec_grid(m)));
        assert(found.nearest@[i] <= found.nearest@[best]);
    }
    assert forall|m: int|
        0 <= m < n && spec_candidate(
            anchors,
            theme,
            bounds,
            #[trigger] spec_grid(m),
        ) implies spec_nearest2(before, spec_grid(m)) < spec_nearest2(before, spec_grid(n)) by {
        let i = choose|i: int| 0 <= i < found.places@.len() && #[trigger] found.places@[i] == m;
        if i > best {
            assert(found.places@[best] < found.places@[i]);
        }
        assert(i != best);
        assert(found.nearest@[i] as int == spec_nearest2(before, spec_grid(m)));
        assert(found.nearest@[i] < found.nearest@[best]);
    }
}

/// PX-7. When the farthest candidate is within the gap, every candidate
/// is.
proof fn lemma_none_far(
    anchors: Seq<Rgb>,
    theme: ThemeColours,
    bounds: Expansion,
    palette: Seq<Rgb>,
    found: Candidates,
    best: int,
)
    requires
        spec_listed(found, anchors, theme, bounds, spec_grid_len()),
        spec_nearest_to(found, palette),
        0 <= best < found.nearest@.len(),
        forall|i: int|
            0 <= i < found.nearest@.len() ==> #[trigger] found.nearest@[i] <= found.nearest@[best],
        found.nearest@[best] < spec_gap2(bounds),
    ensures
        forall|m: int|
            0 <= m < spec_grid_len() && spec_candidate(
                anchors,
                theme,
                bounds,
                #[trigger] spec_grid(m),
            ) ==> spec_nearest2(palette, spec_grid(m)) < spec_gap2(bounds),
{
    assert forall|m: int|
        0 <= m < spec_grid_len() && spec_candidate(
            anchors,
            theme,
            bounds,
            #[trigger] spec_grid(m),
        ) implies spec_nearest2(palette, spec_grid(m)) < spec_gap2(bounds) by {
        let i = choose|i: int| 0 <= i < found.places@.len() && #[trigger] found.places@[i] == m;
        assert(found.nearest@[i] as int == spec_nearest2(palette, spec_grid(m)));
        assert(found.nearest@[i] <= found.nearest@[best]);
    }
}

/// PX-6. A pick added to the palette keeps the picks before it.
proof fn lemma_picks_grow(
    anchors: Seq<Rgb>,
    theme: ThemeColours,
    bounds: Expansion,
    before: Seq<Rgb>,
    n: int,
)
    requires
        anchors.len() <= before.len(),
        forall|k: int|
            anchors.len() <= k < before.len() ==> #[trigger] spec_added_by_pick(
                anchors,
                theme,
                bounds,
                before,
                k,
            ),
        spec_is_pick(anchors, theme, bounds, before, n),
    ensures
        forall|k: int|
            anchors.len() <= k < before.len() + 1 ==> #[trigger] spec_added_by_pick(
                anchors,
                theme,
                bounds,
                before.push(spec_grid(n)),
                k,
            ),
{
    let after = before.push(spec_grid(n));
    assert forall|k: int|
        anchors.len() <= k < before.len() + 1 implies #[trigger] spec_added_by_pick(
        anchors,
        theme,
        bounds,
        after,
        k,
    ) by {
        assert(after.subrange(0, k) =~= before.subrange(0, k));
        if k == before.len() {
            assert(after.subrange(0, k) =~= before);
            assert(after[k] == spec_grid(n));
            assert(spec_is_pick(anchors, theme, bounds, after.subrange(0, k), n));
        } else {
            let m = choose|m: int|
                spec_is_pick(anchors, theme, bounds, before.subrange(0, k), m) && before[k]
                    == spec_grid(m);
            assert(spec_added_by_pick(anchors, theme, bounds, before, k));
            assert(after[k] == before[k]);
            assert(spec_is_pick(anchors, theme, bounds, after.subrange(0, k), m));
        }
    }
}

/// PX-4, PX-6. What a colour added by a pick is: the grid's colour at the
/// pick's place, which may be added.
proof fn lemma_added(
    anchors: Seq<Rgb>,
    theme: ThemeColours,
    bounds: Expansion,
    out: Seq<Rgb>,
    k: int,
) -> (n: int)
    requires
        0 <= k < out.len(),
        spec_added_by_pick(anchors, theme, bounds, out, k),
    ensures
        spec_is_pick(anchors, theme, bounds, out.subrange(0, k), n),
        out[k] == spec_grid(n),
        0 <= n < spec_grid_len(),
        spec_candidate(anchors, theme, bounds, out[k]),
        out[k].red % 5 == 0 && out[k].green % 5 == 0 && out[k].blue % 5 == 0,
{
    let n = choose|n: int|
        spec_is_pick(anchors, theme, bounds, out.subrange(0, k), n) && out[k] == spec_grid(n);
    lemma_grid_steps(n);
    n
}

/// PX-2 to PX-7: what a palette grown as `spec_expansion` says is, clause
/// by clause, as `expand_palette` states it.
#[verifier::spinoff_prover]
proof fn lemma_expansion_says(
    anchors: Seq<Rgb>,
    theme: ThemeColours,
    bounds: Expansion,
    on: bool,
    out: Seq<Rgb>,
)
    requires
        spec_expansion(anchors, theme, bounds, on, out),
    ensures
        spec_expansion(anchors, theme, bounds, on, out),
        !(bounds.allowed && on) ==> out == anchors,
        anchors.len() == 0 ==> out.len() == 0,
        anchors.len() >= 512 ==> out == anchors,
        anchors.len() <= out.len(),
        forall|k: int| 0 <= k < anchors.len() ==> #[trigger] out[k] == anchors[k],
        anchors.len() < 512 ==> out.len() <= 512,
        forall|k: int|
            anchors.len() <= k < out.len() ==> (#[trigger] out[k]).red % 5 == 0 && out[k].green % 5
                == 0 && out[k].blue % 5 == 0,
        forall|k: int| anchors.len() <= k < out.len() ==> spec_chroma(#[trigger] out[k]) >= 30_000,
        forall|k: int|
            anchors.len() <= k < out.len() ==> spec_within_band(
                spec_anchor_points(anchors),
                spec_hue(#[trigger] out[k]),
                spec_lightness(out[k]),
                spec_chroma(out[k]),
                bounds.lightness_band as int,
                bounds.chroma_band as int,
            ),
        forall|k: int, s: int, need: Need|
            anchors.len() <= k < out.len() && 0 <= s < 4 && (forall|a: int|
                0 <= a < anchors.len() ==> spec_meets(anchors[a], spec_surfaces(theme)[s], need))
                ==> #[trigger] spec_meets(out[k], spec_surfaces(theme)[s], need),
        forall|i: int, j: int|
            0 <= i < j < out.len() && anchors.len() <= j ==> spec_distance2(
                #[trigger] out[i],
                #[trigger] out[j],
            ) >= spec_gap2(bounds),
        forall|k: int|
            anchors.len() <= k && k + 1 < out.len() ==> spec_nearest2(
                out.subrange(0, k),
                #[trigger] out[k],
            ) >= spec_nearest2(out.subrange(0, k + 1), out[k + 1]),
        spec_expanding(anchors, bounds, on) && out.len() < 512 ==> forall|m: int|
            0 <= m < spec_grid_len() && spec_candidate(
                anchors,
                theme,
                bounds,
                #[trigger] spec_grid(m),
            ) ==> exists|i: int|
                0 <= i < out.len() && spec_distance2(out[i], spec_grid(m)) < spec_gap2(bounds),
{
    if spec_expanding(anchors, bounds, on) {
        let count = anchors.len() as int;
        assert forall|k: int| 0 <= k < count implies #[trigger] out[k] == anchors[k] by {
            assert(out.subrange(0, count)[k] == out[k]);
        }
        assert forall|k: int| count <= k < out.len() implies (#[trigger] out[k]).red % 5 == 0
            && out[k].green % 5 == 0 && out[k].blue % 5 == 0 && spec_chroma(out[k]) >= 30_000
            && spec_within_band(
            spec_anchor_points(anchors),
            spec_hue(out[k]),
            spec_lightness(out[k]),
            spec_chroma(out[k]),
            bounds.lightness_band as int,
            bounds.chroma_band as int,
        ) by {
            lemma_added(anchors, theme, bounds, out, k);
        }
        assert forall|k: int, s: int, need: Need|
            count <= k < out.len() && 0 <= s < 4 && (forall|a: int|
                0 <= a < count ==> spec_meets(
                    anchors[a],
                    spec_surfaces(theme)[s],
                    need,
                )) implies #[trigger] spec_meets(out[k], spec_surfaces(theme)[s], need) by {
            lemma_added(anchors, theme, bounds, out, k);
            let surface = spec_surfaces(theme)[s];
            assert(spec_above_floor_on(anchors, out[k], surface));
            let a = choose|a: int|
                0 <= a < anchors.len() && spec_as_contrasting(out[k], anchors[a], surface);
            assert(spec_meets(anchors[a], surface, need));
            lemma_px4_as_contrasting_meets_what_the_anchor_meets(out[k], anchors[a], surface, need);
        }
        assert forall|i: int, j: int| 0 <= i < j < out.len() && count <= j implies spec_distance2(
            #[trigger] out[i],
            #[trigger] out[j],
        ) >= spec_gap2(bounds) by {
            lemma_added(anchors, theme, bounds, out, j);
            lemma_nearest_le(out.subrange(0, j), out[j], i);
            assert(out.subrange(0, j)[i] == out[i]);
        }
        assert forall|k: int| count <= k && k + 1 < out.len() implies spec_nearest2(
            out.subrange(0, k),
            #[trigger] out[k],
        ) >= spec_nearest2(out.subrange(0, k + 1), out[k + 1]) by {
            let n = lemma_added(anchors, theme, bounds, out, k);
            let next = lemma_added(anchors, theme, bounds, out, k + 1);
            assert(spec_candidate(anchors, theme, bounds, spec_grid(next)));
            assert(spec_nearest2(out.subrange(0, k), spec_grid(next)) <= spec_nearest2(
                out.subrange(0, k),
                spec_grid(n),
            ));
            assert(out.subrange(0, k + 1) =~= out.subrange(0, k).push(out[k]));
            lemma_nearest_shrinks(out.subrange(0, k), out[k], out[k + 1]);
        }
        if out.len() < 512 {
            assert forall|m: int|
                0 <= m < spec_grid_len() && spec_candidate(
                    anchors,
                    theme,
                    bounds,
                    #[trigger] spec_grid(m),
                ) implies exists|i: int|
                0 <= i < out.len() && spec_distance2(out[i], spec_grid(m)) < spec_gap2(bounds) by {
                lemma_nearest_attained(out, spec_grid(m));
            }
        }
    }
}

/// PX-4. Of two points, which is the one at or before a hue.
proof fn lemma_two_before(points: Seq<(int, int, int)>, h: int, i: int)
    requires
        points.len() == 2,
        0 <= i < 2,
        spec_back(h, points[i].0) <= spec_back(h, points[0].0),
        spec_back(h, points[i].0) <= spec_back(h, points[1].0),
        i == 1 ==> spec_back(h, points[1].0) < spec_back(h, points[0].0),
    ensures
        spec_is_before(points, h, i),
{
    assert forall|j: int| 0 <= j < points.len() implies spec_back(h, points[i].0) <= spec_back(
        h,
        (#[trigger] points[j]).0,
    ) by {
        if j != 0 {
            assert(j == 1);
        }
    }
}

/// PX-4. Of two points, which is the one after a hue.
proof fn lemma_two_after(points: Seq<(int, int, int)>, h: int, i: int)
    requires
        points.len() == 2,
        0 <= i < 2,
        spec_ahead(h, points[i].0) <= spec_ahead(h, points[0].0),
        spec_ahead(h, points[i].0) <= spec_ahead(h, points[1].0),
        i == 1 ==> spec_ahead(h, points[1].0) < spec_ahead(h, points[0].0),
    ensures
        spec_is_after(points, h, i),
{
    assert forall|j: int| 0 <= j < points.len() implies spec_ahead(h, points[i].0) <= spec_ahead(
        h,
        (#[trigger] points[j]).0,
    ) by {
        if j != 0 {
            assert(j == 1);
        }
    }
}

/// PX-4. One point is the one before and after every hue.
proof fn lemma_one_point(points: Seq<(int, int, int)>, h: int)
    requires
        points.len() == 1,
    ensures
        spec_is_before(points, h, 0),
        spec_is_after(points, h, 0),
{
}

/// PX-4. The band cases half way between the two points, with bands.
proof fn lemma_band_cases_across()
    ensures
        spec_within_band(spec_two_points(), 9_000, 670_000, 150_000, 70_000, 50_000),
        spec_within_band(spec_two_points(), 9_000, 530_000, 100_000, 70_000, 50_000),
        !spec_within_band(spec_two_points(), 9_000, 670_001, 150_000, 70_000, 50_000),
        !spec_within_band(spec_two_points(), 9_000, 600_000, 99_999, 70_000, 50_000),
{
    let two = spec_two_points();
    assert(two[0] == (0int, 500_000int, 100_000int));
    assert(two[1] == (18_000int, 700_000int, 200_000int));
    lemma_two_before(two, 9_000, 0);
    lemma_two_after(two, 9_000, 1);
    assert(spec_back(9_000, 0) == 9_000);
    assert(spec_ahead(9_000, 18_000) == 9_000);
    lemma_band_in_numbers(
        two,
        9_000,
        0,
        1,
        0,
        500_000,
        100_000,
        18_000,
        700_000,
        200_000,
        9_000,
        9_000,
        670_000,
        150_000,
        70_000,
        50_000,
    );
    lemma_band_in_numbers(
        two,
        9_000,
        0,
        1,
        0,
        500_000,
        100_000,
        18_000,
        700_000,
        200_000,
        9_000,
        9_000,
        530_000,
        100_000,
        70_000,
        50_000,
    );
    lemma_band_in_numbers(
        two,
        9_000,
        0,
        1,
        0,
        500_000,
        100_000,
        18_000,
        700_000,
        200_000,
        9_000,
        9_000,
        670_001,
        150_000,
        70_000,
        50_000,
    );
    lemma_band_in_numbers(
        two,
        9_000,
        0,
        1,
        0,
        500_000,
        100_000,
        18_000,
        700_000,
        200_000,
        9_000,
        9_000,
        600_000,
        99_999,
        70_000,
        50_000,
    );
}

/// PX-4. The band cases the other way round, at the anchors' own hues and
/// a quarter of the way.
proof fn lemma_band_cases_at_anchors()
    ensures
        spec_within_band(spec_two_points(), 27_000, 600_000, 150_000, 0, 0),
        !spec_within_band(spec_two_points(), 27_000, 600_001, 150_000, 0, 0),
        spec_within_band(spec_two_points(), 0, 500_000, 100_000, 0, 0),
        spec_within_band(spec_two_points(), 18_000, 700_000, 200_000, 0, 0),
        spec_within_band(spec_two_points(), 4_500, 550_000, 125_000, 0, 0),
{
    let two = spec_two_points();
    lemma_two_before(two, 27_000, 1);
    lemma_two_after(two, 27_000, 0);
    lemma_two_before(two, 0, 0);
    lemma_two_after(two, 0, 1);
    lemma_two_before(two, 18_000, 1);
    lemma_two_after(two, 18_000, 0);
    lemma_two_before(two, 4_500, 0);
    lemma_two_after(two, 4_500, 1);
    assert(two[0] == (0int, 500_000int, 100_000int));
    assert(two[1] == (18_000int, 700_000int, 200_000int));
    assert(spec_back(27_000, 18_000) == 9_000);
    assert(spec_ahead(27_000, 0) == 9_000);
    assert(spec_back(0, 0) == 0);
    assert(spec_ahead(0, 18_000) == 18_000);
    assert(spec_back(18_000, 18_000) == 0);
    assert(spec_ahead(18_000, 0) == 18_000);
    assert(spec_back(4_500, 0) == 4_500);
    assert(spec_ahead(4_500, 18_000) == 13_500);
    lemma_band_in_numbers(
        two,
        27_000,
        1,
        0,
        18_000,
        700_000,
        200_000,
        0,
        500_000,
        100_000,
        9_000,
        9_000,
        600_000,
        150_000,
        0,
        0,
    );
    lemma_band_in_numbers(
        two,
        27_000,
        1,
        0,
        18_000,
        700_000,
        200_000,
        0,
        500_000,
        100_000,
        9_000,
        9_000,
        600_001,
        150_000,
        0,
        0,
    );
    lemma_band_in_numbers(
        two,
        0,
        0,
        1,
        0,
        500_000,
        100_000,
        18_000,
        700_000,
        200_000,
        0,
        18_000,
        500_000,
        100_000,
        0,
        0,
    );
    lemma_band_in_numbers(
        two,
        18_000,
        1,
        0,
        18_000,
        700_000,
        200_000,
        0,
        500_000,
        100_000,
        0,
        18_000,
        700_000,
        200_000,
        0,
        0,
    );
    lemma_band_in_numbers(
        two,
        4_500,
        0,
        1,
        0,
        500_000,
        100_000,
        18_000,
        700_000,
        200_000,
        4_500,
        13_500,
        550_000,
        125_000,
        0,
        0,
    );
}

/// PX-4. The band cases of one point alone and of two at one hue.
proof fn lemma_band_cases_one_and_twin()
    ensures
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
    let one = seq![(12_000int, 600_000int, 120_000int)];
    let twin = spec_twin_points();
    lemma_two_before(twin, 0, 0);
    lemma_two_after(twin, 0, 0);
    lemma_one_point(one, 30_000);
    lemma_one_point(one, 12_000);
    lemma_band_from(one, 30_000, 0, 0, 600_000, 120_000, 0, 0);
    lemma_band_from(one, 12_000, 0, 0, 600_000, 120_000, 0, 0);
    lemma_band_from(one, 30_000, 0, 0, 600_000, 120_001, 0, 0);
    lemma_band_from(twin, 0, 0, 0, 400_000, 100_000, 0, 0);
    lemma_band_from(twin, 0, 0, 0, 600_000, 100_000, 0, 0);
}

/// UC-10. Red's Oklab lightness and chroma.
proof fn lemma_red_in_values()
    ensures
        spec_lightness(Rgb { red: 255, green: 0, blue: 0 }) == 627_955,
        spec_chroma(Rgb { red: 255, green: 0, blue: 0 }) == 257_683,
{
    crate::rich_text::lemma_hs7_linear_in_values(0);
    let red = Rgb { red: 255, green: 0, blue: 0 };
    lemma_lab_from_roots(red, 744_235, 596_182, 445_305);
    assert(spec_lab(red) == (627_955int, 224_864int, 125_846int));
    lemma_chroma_from(red, 627_955, 224_864, 125_846, 257_683);
}

/// UC-10. The dull olive's Oklab lightness and chroma.
proof fn lemma_olive_in_values()
    ensures
        spec_lightness(Rgb { red: 128, green: 112, blue: 64 }) == 548_843,
        spec_chroma(Rgb { red: 128, green: 112, blue: 64 }) == 69_327,
{
    crate::rich_text::lemma_hs7_linear_in_values(0);
    let olive = Rgb { red: 128, green: 112, blue: 64 };
    lemma_lab_from_roots(olive, 563_074, 544_611, 459_503);
    assert(spec_lab(olive) == (548_843int, -1_829int, 69_303int));
    lemma_chroma_from(olive, 548_843, -1_829, 69_303, 69_327);
}

/// PX-1. A colour's chroma from its Oklab values and the root of their
/// square.
proof fn lemma_chroma_from(colour: Rgb, l: int, a: int, b: int, root: int)
    requires
        spec_lab(colour) == (l, a, b),
        spec_is_square_root(a * a + b * b, root),
    ensures
        spec_chroma(colour) == root,
{
    lemma_square_root_is(a * a + b * b, root);
}

/// PX-4. `spec_as_contrasting` over the three luminances.
spec fn spec_contrast_of(colour: int, anchor: int, surface: int) -> bool {
    let c = colour + 5_000_000;
    let a = anchor + 5_000_000;
    let s = surface + 5_000_000;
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

/// PX-4. Whether a colour is as contrasting as an anchor depends only on
/// the three luminances.
proof fn lemma_as_contrasting_of(colour: Rgb, anchor: Rgb, surface: Rgb)
    ensures
        spec_as_contrasting(colour, anchor, surface) == spec_contrast_of(
            spec_luminance(colour),
            spec_luminance(anchor),
            spec_luminance(surface),
        ),
{
}

/// PX-4. `lemma_band_from` with the points either side and the ways to
/// them given.
proof fn lemma_band_at(
    points: Seq<(int, int, int)>,
    h: int,
    before: int,
    after: int,
    a: (int, int, int),
    b: (int, int, int),
    p: int,
    q: int,
    lightness: int,
    chroma: int,
    lightness_band: int,
    chroma_band: int,
)
    requires
        spec_is_before(points, h, before),
        spec_is_after(points, h, after),
        points[before] == a,
        points[after] == b,
        spec_back(h, a.0) == p,
        spec_ahead(h, b.0) == q,
    ensures
        spec_within_band(points, h, lightness, chroma, lightness_band, chroma_band) == (spec_abs(
            lightness * (p + q) - a.1 * (p + q) - p * (b.1 - a.1),
        ) <= lightness_band * (p + q) && spec_abs(
            chroma * (p + q) - a.2 * (p + q) - p * (b.2 - a.2),
        ) <= chroma_band * (p + q)),
{
    lemma_band_from(points, h, before, after, lightness, chroma, lightness_band, chroma_band);
}

/// PX-4. `lemma_band_at` with every value a number, so that the products
/// are of numbers.
proof fn lemma_band_in_numbers(
    points: Seq<(int, int, int)>,
    h: int,
    before: int,
    after: int,
    a0: int,
    a1: int,
    a2: int,
    b0: int,
    b1: int,
    b2: int,
    p: int,
    q: int,
    lightness: int,
    chroma: int,
    lightness_band: int,
    chroma_band: int,
)
    requires
        spec_is_before(points, h, before),
        spec_is_after(points, h, after),
        points[before] == (a0, a1, a2),
        points[after] == (b0, b1, b2),
        spec_back(h, a0) == p,
        spec_ahead(h, b0) == q,
    ensures
        spec_within_band(points, h, lightness, chroma, lightness_band, chroma_band) == (spec_abs(
            lightness * (p + q) - a1 * (p + q) - p * (b1 - a1),
        ) <= lightness_band * (p + q) && spec_abs(chroma * (p + q) - a2 * (p + q) - p * (b2 - a2))
            <= chroma_band * (p + q)),
{
    lemma_band_at(
        points,
        h,
        before,
        after,
        (a0, a1, a2),
        (b0, b1, b2),
        p,
        q,
        lightness,
        chroma,
        lightness_band,
        chroma_band,
    );
}

} // verus!
