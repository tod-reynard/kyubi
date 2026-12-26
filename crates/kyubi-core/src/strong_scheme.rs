// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Strengthened colour schemes: a high-contrast scheme made from an ordinary
//! one, for a theme that leaves its own out.
//!
//! Component 172 of [verification.md](../../../docs/verification.md),
//! properties HC-1 to HC-7, from D1003, with D883 and D400. The shell sorts
//! a scheme's colours by what they are for into [`SchemeColours`], asks
//! [`strengthen`] once, and puts each answer back in its place.
//!
//! The mix, the contrast and the search for a readable colour are those of
//! [`crate::theme_lookup`] (TK-6 to TK-8), in integers.
use crate::appearance::ThemeMode;
use crate::rich_text::Rgb;
#[cfg(verus_only)]
use crate::rich_text::spec_luminance;
#[cfg(verus_only)]
use crate::theme_lookup::{Contrast, Pole, spec_mix, spec_readable, spec_reads_on};
use vstd::prelude::*;

verus! {

/// HC-1. How far a ground is mixed with white or black, in steps of 1/255:
/// two thirds of the way (D1003).
pub const SHARE: u32 = 170;

/// Colours that things are filled with, and the one colour of what is
/// written on all of them. The accent and the badge of mentions, which share
/// `on_accent`, are one of these.
pub struct Filled {
    /// The colours that fill something, such as a button or a badge. Each
    /// lies on the scheme's grounds.
    pub colours: Vec<Rgb>,
    /// The colour of the text on every one of them.
    pub ink: Rgb,
}

/// The colours of a scheme, by what each is for. The caller chooses the
/// places, and an answer has its colours at the same ones.
pub struct SchemeColours {
    /// What lies behind text: panels, rows in each of their states, and
    /// what stands behind code.
    pub grounds: Vec<Rgb>,
    /// What is read on any of the grounds: text, links, names.
    pub texts: Vec<Rgb>,
    /// What is seen on any of the grounds and need not be read as text is:
    /// the outlines of controls, lines between rows, and the text of what
    /// is unavailable.
    pub lines: Vec<Rgb>,
    /// What is filled with a colour, and the text on it.
    pub fills: Vec<Filled>,
}

/// HC-1. What the grounds of a scheme are mixed with: white in a light one,
/// black in a dark one.
pub closed spec fn spec_pole(mode: ThemeMode) -> Pole {
    match mode {
        ThemeMode::Light => Pole::White,
        ThemeMode::Dark => Pole::Black,
    }
}

/// HC-1. The grounds, each mixed two thirds of the way to white or to black.
pub closed spec fn spec_grounds(grounds: Seq<Rgb>, mode: ThemeMode) -> Seq<Rgb> {
    grounds.map_values(|ground: Rgb| spec_mix(ground, spec_pole(mode), SHARE as int))
}

/// HC-2. A colour moved by the fewest steps to a contrast on every one of
/// `backs` (TK-8), and the colour itself where no mix has it.
pub closed spec fn spec_moved(colour: Rgb, backs: Seq<Rgb>, need: Contrast) -> Rgb {
    match spec_readable(colour, backs, need) {
        Some(found) => found,
        None => colour,
    }
}

/// HC-2. Several colours, each moved by itself.
pub closed spec fn spec_all_moved(colours: Seq<Rgb>, backs: Seq<Rgb>, need: Contrast) -> Seq<Rgb> {
    colours.map_values(|colour: Rgb| spec_moved(colour, backs, need))
}

/// HC-1, a second time: a third of a channel's way from white, or from
/// black, is left. `after` is the whole number nearest to that.
pub open spec fn spec_a_third(before: u8, after: u8, mode: ThemeMode) -> bool {
    match mode {
        ThemeMode::Light => -1 <= 3 * (255 - after) - (255 - before) <= 1,
        ThemeMode::Dark => -1 <= 3 * after - before <= 1,
    }
}

/// HC-1, a second time: the same of a whole colour.
pub open spec fn spec_a_third_is_left(before: Rgb, after: Rgb, mode: ThemeMode) -> bool {
    &&& spec_a_third(before.red, after.red, mode)
    &&& spec_a_third(before.green, after.green, mode)
    &&& spec_a_third(before.blue, after.blue, mode)
}

/// HC-2 to HC-5, a second time: whether two colours have a contrast of at
/// least `tenfold` tenths to one, in numbers: WCAG's (L1 + 0.05) /
/// (L2 + 0.05), whichever is the lighter, with white's luminance
/// 100,000,000.
pub open spec fn spec_has(fore: Rgb, back: Rgb, tenfold: int) -> bool {
    let one = spec_luminance(fore) + 5_000_000;
    let other = spec_luminance(back) + 5_000_000;
    10 * one >= tenfold * other || 10 * other >= tenfold * one
}

/// HC-2 to HC-5, a second time: whether every one of `fores` has that
/// contrast on every one of `backs`.
pub open spec fn spec_all_have(fores: Seq<Rgb>, backs: Seq<Rgb>, tenfold: int) -> bool {
    forall|i: int, j: int|
        0 <= i < fores.len() && 0 <= j < backs.len() ==> #[trigger] spec_has(
            fores[i],
            backs[j],
            tenfold,
        )
}

/// HC-2 to HC-4, a second time: whether `after` is `before` moved as little
/// as it takes: after some number of steps towards white, or towards black
/// where white does not do with as many, and no mix after fewer does.
pub open spec fn spec_as_little(before: Rgb, after: Rgb, backs: Seq<Rgb>, need: Contrast) -> bool {
    exists|steps: int|
        {
            &&& 0 <= steps <= 255
            &&& after == #[trigger] spec_mix(before, Pole::White, steps) || (after == spec_mix(
                before,
                Pole::Black,
                steps,
            ) && !spec_reads_on(spec_mix(before, Pole::White, steps), backs, need))
            &&& forall|fewer: int, pole: Pole|
                0 <= fewer < steps ==> !spec_reads_on(
                    #[trigger] spec_mix(before, pole, fewer),
                    backs,
                    need,
                )
        }
}

/// HC-2 to HC-4, a second time: the same of several colours, place by place.
pub open spec fn spec_all_as_little(
    before: Seq<Rgb>,
    after: Seq<Rgb>,
    backs: Seq<Rgb>,
    need: Contrast,
) -> bool {
    &&& after.len() == before.len()
    &&& forall|i: int|
        0 <= i < before.len() ==> spec_as_little(before[i], #[trigger] after[i], backs, need)
}

/// HC-5. The colour that has 7:1 on every ground of a strengthened scheme:
/// black in a light one, white in a dark one.
pub open spec fn spec_against(mode: ThemeMode) -> Rgb {
    match mode {
        ThemeMode::Light => Rgb { red: 0, green: 0, blue: 0 },
        ThemeMode::Dark => Rgb { red: 255, green: 255, blue: 255 },
    }
}

/// HC-5. The colour that has 7:1 on everything that is filled in a
/// strengthened scheme: white in a light one, black in a dark one.
pub open spec fn spec_along(mode: ThemeMode) -> Rgb {
    match mode {
        ThemeMode::Light => Rgb { red: 255, green: 255, blue: 255 },
        ThemeMode::Dark => Rgb { red: 0, green: 0, blue: 0 },
    }
}

/// Makes a high-contrast scheme from an ordinary one. `scheme` holds the
/// ordinary one's colours by what they are for, and `mode` says whether it
/// is a light or a dark one.
///
/// - HC-1: every ground is mixed two thirds of the way, 170 of 255 steps, to
///   white in a light scheme and to black in a dark one (TK-6).
/// - HC-2: every text is then moved by the fewest steps to 7:1 on every new
///   ground, as [`crate::theme_lookup::readable`] does (TK-8). One that has
///   it is not changed.
/// - HC-3: every line likewise, to 4.5:1.
/// - HC-4: every colour that fills something likewise, to 7:1, and then the
///   text on it to 7:1 on every new colour that it is written on. The
///   grounds have no say in that text.
/// - HC-5: this always works. Whatever the colours are, everything has the
///   contrast named above as long as there is one ground.
/// - HC-6: the answer has as many colours of each kind as were given, at
///   the same places.
/// - HC-7: the function has no precondition and never panics. Without a
///   ground, texts, lines and what fills something stay as they are, and a
///   text on a filled colour does where no mix has 7:1.
pub fn strengthen(scheme: &SchemeColours, mode: ThemeMode) -> (r: SchemeColours)
    ensures
        r.grounds@ == spec_grounds(scheme.grounds@, mode),
        r.texts@ == spec_all_moved(scheme.texts@, r.grounds@, Contrast::Seven),
        r.lines@ == spec_all_moved(scheme.lines@, r.grounds@, Contrast::FourAndAHalf),
        r.fills@.len() == scheme.fills@.len(),
        forall|i: int|
            0 <= i < r.fills@.len() ==> (#[trigger] r.fills@[i]).colours@ == spec_all_moved(
                scheme.fills@[i].colours@,
                r.grounds@,
                Contrast::Seven,
            ) && r.fills@[i].ink == spec_moved(
                scheme.fills@[i].ink,
                r.fills@[i].colours@,
                Contrast::Seven,
            ),
        // HC-1, a second time, in thirds.
        r.grounds@.len() == scheme.grounds@.len(),
        forall|i: int|
            0 <= i < r.grounds@.len() ==> spec_a_third_is_left(
                scheme.grounds@[i],
                #[trigger] r.grounds@[i],
                mode,
            ),
        // HC-5, a second time, in numbers: everything can be read, whatever
        // the colours were.
        spec_all_have(r.texts@, r.grounds@, 70),
        spec_all_have(r.lines@, r.grounds@, 45),
        forall|i: int|
            0 <= i < r.fills@.len() ==> spec_all_have(
                (#[trigger] r.fills@[i]).colours@,
                r.grounds@,
                70,
            ),
        r.grounds@.len() > 0 ==> forall|i: int|
            0 <= i < r.fills@.len() ==> spec_all_have(
                seq![(#[trigger] r.fills@[i]).ink],
                r.fills@[i].colours@,
                70,
            ),
        // HC-2 to HC-4 and HC-6, a second time: and nothing was moved
        // further than that takes, or to another place.
        spec_all_as_little(scheme.texts@, r.texts@, r.grounds@, Contrast::Seven),
        spec_all_as_little(scheme.lines@, r.lines@, r.grounds@, Contrast::FourAndAHalf),
        forall|i: int|
            0 <= i < r.fills@.len() ==> spec_all_as_little(
                scheme.fills@[i].colours@,
                (#[trigger] r.fills@[i]).colours@,
                r.grounds@,
                Contrast::Seven,
            ),
        r.grounds@.len() > 0 ==> forall|i: int|
            0 <= i < r.fills@.len() ==> spec_as_little(
                scheme.fills@[i].ink,
                (#[trigger] r.fills@[i]).ink,
                r.fills@[i].colours@,
                Contrast::Seven,
            ),
        // HC-7. Without a ground there is nothing to be read on.
        r.grounds@.len() == 0 ==> r.texts@ == scheme.texts@ && r.lines@ == scheme.lines@ && forall|
            i: int,
        |
            0 <= i < r.fills@.len() ==> (#[trigger] r.fills@[i]).colours@
                == scheme.fills@[i].colours@,
{
    let _ = (scheme, mode);
    SchemeColours { grounds: Vec::new(), texts: Vec::new(), lines: Vec::new(), fills: Vec::new() }
}

/// HC-1, in values. Black, `#111111`, the middle grey and white become
/// `#aaaaaa`, `#b0b0b0`, `#d5d5d5` and white in a light scheme, and black,
/// `#060606`, `#2b2b2b` and `#555555` in a dark one.
pub proof fn lemma_hc1_grounds_in_values()
    ensures
        ({
            let grey = |v: u8| Rgb { red: v, green: v, blue: v };
            let four = seq![grey(0), grey(0x11), grey(0x80), grey(255)];
            &&& spec_grounds(four, ThemeMode::Light) =~= seq![
                grey(0xaa),
                grey(0xb0),
                grey(0xd5),
                grey(255),
            ]
            &&& spec_grounds(four, ThemeMode::Dark) =~= seq![
                grey(0),
                grey(0x06),
                grey(0x2b),
                grey(0x55),
            ]
        }),
{
}

/// HC-1. How light the grounds of a light scheme are, and how dark those of
/// a dark one, whatever they were: no channel is below 170 in the one or
/// above 85 in the other, so no luminance is below 0.402 or above 0.0908.
pub proof fn lemma_hc1_a_ground_is_light_or_dark(ground: Rgb, mode: ThemeMode)
    ensures
        ({
            let made = spec_mix(ground, spec_pole(mode), SHARE as int);
            match mode {
                ThemeMode::Light => made.red >= 170 && made.green >= 170 && made.blue >= 170
                    && spec_luminance(made) >= 40_200_000,
                ThemeMode::Dark => made.red <= 85 && made.green <= 85 && made.blue <= 85
                    && spec_luminance(made) <= 9_080_000,
            }
        }),
{
}

/// HC-5. Why a text and a line always have an answer: in a light scheme
/// black has 9.04:1 on the darkest ground there can be, and in a dark one
/// white has 7.45:1 on the lightest.
pub proof fn lemma_hc5_black_or_white_reads_on_the_grounds(grounds: Seq<Rgb>, mode: ThemeMode)
    ensures
        spec_reads_on(spec_against(mode), spec_grounds(grounds, mode), Contrast::Seven),
        spec_reads_on(spec_against(mode), spec_grounds(grounds, mode), Contrast::FourAndAHalf),
{
}

/// HC-5. Why the text on what is filled always has an answer, on however
/// many colours at once: what has 7:1 on a ground of a light scheme is so
/// dark that white has 7:1 on it, and what has it on a ground of a dark one
/// so light that black does.
pub proof fn lemma_hc5_white_or_black_reads_on_the_fills(
    fills: Seq<Rgb>,
    grounds: Seq<Rgb>,
    mode: ThemeMode,
)
    requires
        grounds.len() > 0,
        spec_all_have(fills, spec_grounds(grounds, mode), 70),
    ensures
        spec_reads_on(spec_along(mode), fills, Contrast::Seven),
{
}

/// HC-2 to HC-5, in values, on the widest grounds there can be, black and
/// white at once. In a light scheme they become `#aaaaaa` and white; on them
/// `#888888` becomes `#202020` as a text or a fill and `#3f3f3f` as a line,
/// and as a text on that fill `#aaaaaa`; a red text becomes `#4a0000`, still
/// a red. In a dark one the grounds become black and `#555555`, and
/// `#888888` becomes `#f8f8f8`, `#c9c9c9` and `#555555`. White on `#202020`
/// and black on `#f8f8f8` stay.
pub proof fn lemma_hc5_the_hardest_grounds_in_values()
    ensures
        ({
            let grey = |v: u8| Rgb { red: v, green: v, blue: v };
            let light = seq![grey(0xaa), grey(255)];
            let dark = seq![grey(0), grey(0x55)];
            let middle = grey(0x88);
            &&& spec_moved(middle, light, Contrast::Seven) == grey(0x20)
            &&& spec_moved(middle, light, Contrast::FourAndAHalf) == grey(0x3f)
            &&& spec_moved(middle, seq![grey(0x20)], Contrast::Seven) == grey(0xaa)
            &&& spec_moved(grey(255), seq![grey(0x20)], Contrast::Seven) == grey(255)
            &&& spec_moved(Rgb { red: 255, green: 0, blue: 0 }, light, Contrast::Seven) == (Rgb {
                red: 0x4a,
                green: 0,
                blue: 0,
            })
            &&& spec_moved(middle, dark, Contrast::Seven) == grey(0xf8)
            &&& spec_moved(middle, dark, Contrast::FourAndAHalf) == grey(0xc9)
            &&& spec_moved(middle, seq![grey(0xf8)], Contrast::Seven) == grey(0x55)
            &&& spec_moved(grey(0), seq![grey(0xf8)], Contrast::Seven) == grey(0)
        }),
{
}

/// HC-7, in values. Without a ground nothing moves a fill, so it may be a
/// middle grey, on which no colour has 7:1. The text on it then stays.
pub proof fn lemma_hc7_without_a_ground_in_values(any: Rgb)
    ensures
        ({
            let middle = Rgb { red: 0x77, green: 0x77, blue: 0x77 };
            &&& spec_moved(any, Seq::empty(), Contrast::Seven) == any
            &&& spec_moved(any, seq![middle], Contrast::Seven) == any
        }),
{
}

} // verus!
