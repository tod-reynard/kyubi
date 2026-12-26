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
use crate::rich_text::{
    lemma_hs7_linear_in_strengthened_schemes, lemma_hs7_luminance_lies_between_black_and_white,
    lemma_hs7_luminance_rises, lemma_hs7_the_luminance_by_channels,
};
#[cfg(verus_only)]
use crate::rich_text::{spec_linear, spec_luminance};
use crate::theme_lookup::{Contrast, Pole, mix, readable};
#[cfg(verus_only)]
use crate::theme_lookup::{
    lemma_contrasts_are, lemma_greys_contrast, lemma_no_step_is_the_colour, lemma_steps_passed,
    lemma_tk6_a_grey_stays_a_grey, lemma_tk6_a_mix_by_channels, lemma_tk6_a_mix_is_the_nearest,
    lemma_tk8_a_step_of_the_search,
};
#[cfg(verus_only)]
use crate::theme_lookup::{
    spec_contrasts, spec_grey, spec_mix, spec_mix_channel, spec_readable, spec_readable_from,
    spec_reads_on,
};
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

/// HC-2 to HC-5. Ten times the ratio of a contrast, as `spec_has` takes it.
spec fn spec_tenths(need: Contrast) -> int {
    match need {
        Contrast::Three => 30,
        Contrast::FourAndAHalf => 45,
        Contrast::Seven => 70,
    }
}

/// HC-5. Whether white or black has the contrast on every one of `backs`, so
/// that every colour has an answer there. It does where there are none.
spec fn spec_an_end_reads(backs: Seq<Rgb>, need: Contrast) -> bool {
    spec_reads_on(Rgb { red: 255, green: 255, blue: 255 }, backs, need) || spec_reads_on(
        Rgb { red: 0, green: 0, blue: 0 },
        backs,
        need,
    )
}

/// HC-4 to HC-7. What `strengthen` promises of one fill.
spec fn spec_filled(before: Filled, after: Filled, grounds: Seq<Rgb>) -> bool {
    &&& after.colours@ == spec_all_moved(before.colours@, grounds, Contrast::Seven)
    &&& after.ink == spec_moved(before.ink, after.colours@, Contrast::Seven)
    &&& spec_all_have(after.colours@, grounds, 70)
    &&& spec_all_as_little(before.colours@, after.colours@, grounds, Contrast::Seven)
    &&& grounds.len() > 0 ==> spec_all_have(seq![after.ink], after.colours@, 70)
    &&& grounds.len() > 0 ==> spec_as_little(before.ink, after.ink, after.colours@, Contrast::Seven)
    &&& grounds.len() == 0 ==> after.colours@ == before.colours@
}

/// Mixes every ground two thirds of the way to white or black (HC-1).
fn mix_grounds(grounds: &[Rgb], mode: ThemeMode) -> (r: Vec<Rgb>)
    ensures
        r@ == spec_grounds(grounds@, mode),
{
    let pole = match mode {
        ThemeMode::Light => Pole::White,
        ThemeMode::Dark => Pole::Black,
    };
    let mut mixed: Vec<Rgb> = Vec::new();
    let mut at = 0;
    while at < grounds.len()
        invariant
            at <= grounds@.len(),
            pole == spec_pole(mode),
            mixed@ =~= spec_grounds(grounds@.take(at as int), mode),
        decreases grounds@.len() - at,
    {
        mixed.push(mix(grounds[at], pole, SHARE));
        at += 1;
    }
    mixed
}

/// Moves one colour to a contrast on every one of `backs` (HC-2), and leaves
/// it where no mix has that.
fn move_one(colour: Rgb, backs: &[Rgb], need: Contrast) -> (r: Rgb)
    ensures
        r == spec_moved(colour, backs@, need),
        spec_an_end_reads(backs@, need) ==> {
            &&& spec_reads_on(r, backs@, need)
            &&& spec_as_little(colour, r, backs@, need)
        },
        spec_reads_on(colour, backs@, need) ==> r == colour,
{
    proof {
        lemma_no_step_is_the_colour(colour);
    }
    match readable(colour, backs, need) {
        Some(found) => found,
        // White and black are mixes too, so neither has the contrast here.
        None => colour,
    }
}

/// Moves each of several colours by itself (HC-2 to HC-4).
fn move_all(colours: &[Rgb], backs: &[Rgb], need: Contrast) -> (r: Vec<Rgb>)
    requires
        spec_an_end_reads(backs@, need),
    ensures
        r@ == spec_all_moved(colours@, backs@, need),
        spec_all_have(r@, backs@, spec_tenths(need)),
        spec_all_as_little(colours@, r@, backs@, need),
        backs@.len() == 0 ==> r@ == colours@,
{
    let mut moved: Vec<Rgb> = Vec::new();
    let mut at = 0;
    while at < colours.len()
        invariant
            at <= colours@.len(),
            spec_an_end_reads(backs@, need),
            moved@.len() == at,
            forall|i: int|
                0 <= i < at ==> {
                    &&& #[trigger] moved@[i] == spec_moved(colours@[i], backs@, need)
                    &&& spec_reads_on(moved@[i], backs@, need)
                    &&& spec_as_little(colours@[i], moved@[i], backs@, need)
                    &&& backs@.len() == 0 ==> moved@[i] == colours@[i]
                },
        decreases colours@.len() - at,
    {
        proof {
            lemma_reads_is_has(colours@[at as int], backs@, need);
        }
        moved.push(move_one(colours[at], backs, need));
        at += 1;
    }
    proof {
        assert forall|i: int, j: int|
            0 <= i < moved@.len() && 0 <= j < backs@.len() implies #[trigger] spec_has(
            moved@[i],
            backs@[j],
            spec_tenths(need),
        ) by {
            lemma_reads_is_has(moved@[i], backs@, need);
        }
    }
    moved
}

/// Moves what is filled and then the text on it (HC-4). `before` is what
/// the grounds were mixed from, in `mode`.
fn move_fill(
    filled: &Filled,
    grounds: &[Rgb],
    Ghost(before): Ghost<Seq<Rgb>>,
    Ghost(mode): Ghost<ThemeMode>,
) -> (r: Filled)
    requires
        grounds@ == spec_grounds(before, mode),
    ensures
        spec_filled(*filled, r, grounds@),
{
    proof {
        lemma_hc5_black_or_white_reads_on_the_grounds(before, mode);
    }
    let colours = move_all(&filled.colours, grounds, Contrast::Seven);
    let ink = move_one(filled.ink, &colours, Contrast::Seven);
    proof {
        if before.len() > 0 {
            lemma_hc5_white_or_black_reads_on_the_fills(colours@, before, mode);
            lemma_reads_is_has(ink, colours@, Contrast::Seven);
        }
    }
    Filled { colours, ink }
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
    let grounds = mix_grounds(&scheme.grounds, mode);
    proof {
        lemma_hc5_black_or_white_reads_on_the_grounds(scheme.grounds@, mode);
        assert forall|i: int| 0 <= i < grounds@.len() implies spec_a_third_is_left(
            scheme.grounds@[i],
            #[trigger] grounds@[i],
            mode,
        ) by {
            lemma_a_third_is_left(scheme.grounds@[i], mode);
        }
    }
    let texts = move_all(&scheme.texts, &grounds, Contrast::Seven);
    let lines = move_all(&scheme.lines, &grounds, Contrast::FourAndAHalf);
    let mut fills: Vec<Filled> = Vec::new();
    let mut at = 0;
    while at < scheme.fills.len()
        invariant
            at <= scheme.fills@.len(),
            grounds@ == spec_grounds(scheme.grounds@, mode),
            fills@.len() == at,
            forall|i: int|
                0 <= i < at ==> spec_filled(scheme.fills@[i], #[trigger] fills@[i], grounds@),
        decreases scheme.fills@.len() - at,
    {
        fills.push(move_fill(&scheme.fills[at], &grounds, Ghost(scheme.grounds@), Ghost(mode)));
        at += 1;
    }
    SchemeColours { grounds, texts, lines, fills }
}

/// HC-2 to HC-5. The contrast of the search (TK-7) is the one said in
/// luminances.
proof fn lemma_reads_is_has(fore: Rgb, backs: Seq<Rgb>, need: Contrast)
    ensures
        spec_reads_on(fore, backs, need) <==> forall|j: int|
            0 <= j < backs.len() ==> #[trigger] spec_has(fore, backs[j], spec_tenths(need)),
{
    lemma_tk8_a_step_of_the_search(fore, backs, need, 0);
    assert forall|j: int| 0 <= j < backs.len() implies (spec_contrasts(
        fore,
        #[trigger] backs[j],
        need,
    ) <==> spec_has(fore, backs[j], spec_tenths(need))) by {
        lemma_contrasts_are(fore, backs[j], need);
    }
}

/// HC-1. What 170 steps leave of a colour, and the bounds of its channels.
proof fn lemma_a_third_is_left(ground: Rgb, mode: ThemeMode)
    ensures
        ({
            let made = spec_mix(ground, spec_pole(mode), SHARE as int);
            &&& spec_a_third_is_left(ground, made, mode)
            &&& match mode {
                ThemeMode::Light => made.red >= 170 && made.green >= 170 && made.blue >= 170,
                ThemeMode::Dark => made.red <= 85 && made.green <= 85 && made.blue <= 85,
            }
        }),
{
    lemma_tk6_a_mix_by_channels(ground, spec_pole(mode), SHARE as int);
    lemma_tk6_a_mix_is_the_nearest(ground.red as int, SHARE as int);
    lemma_tk6_a_mix_is_the_nearest(ground.green as int, SHARE as int);
    lemma_tk6_a_mix_is_the_nearest(ground.blue as int, SHARE as int);
}

/// TK-6. A channel mixed with fewer steps lies between what more steps make
/// of it with black and with white.
proof fn lemma_fewer_steps_move_less(channel: int, fewer: int, steps: int)
    requires
        0 <= channel <= 255,
        0 <= fewer <= steps <= 255,
    ensures
        forall|pole: Pole|
            spec_mix_channel(channel, Pole::Black, steps) <= #[trigger] spec_mix_channel(
                channel,
                pole,
                fewer,
            ) <= spec_mix_channel(channel, Pole::White, steps),
{
    lemma_tk6_a_mix_is_the_nearest(channel, fewer);
    lemma_tk6_a_mix_is_the_nearest(channel, steps);
    assert(0 <= channel * fewer <= channel * steps && 0 <= (255 - channel) * fewer <= (255
        - channel) * steps) by (nonlinear_arith)
        requires
            0 <= channel <= 255,
            0 <= fewer <= steps,
    ;
}

/// HC-5. The search passes over the first steps where one of `backs` has the
/// contrast with neither mix of the last of them: a mix of fewer lies
/// between the two.
proof fn lemma_passed(colour: Rgb, backs: Seq<Rgb>, need: Contrast, at: int, last: int)
    requires
        0 <= at < backs.len(),
        0 <= last <= 255,
        !spec_contrasts(spec_mix(colour, Pole::White, last), backs[at], need),
        !spec_contrasts(spec_mix(colour, Pole::Black, last), backs[at], need),
    ensures
        spec_readable(colour, backs, need) == spec_readable_from(colour, backs, need, last + 1),
{
    let lightest = spec_mix(colour, Pole::White, last);
    let darkest = spec_mix(colour, Pole::Black, last);
    lemma_tk8_a_step_of_the_search(colour, backs, need, 0);
    lemma_tk6_a_mix_by_channels(colour, Pole::White, last);
    lemma_tk6_a_mix_by_channels(colour, Pole::Black, last);
    lemma_contrasts_are(lightest, backs[at], need);
    lemma_contrasts_are(darkest, backs[at], need);
    assert forall|steps: int, pole: Pole| 0 <= steps < last + 1 implies !spec_reads_on(
        #[trigger] spec_mix(colour, pole, steps),
        backs,
        need,
    ) by {
        let mixed = spec_mix(colour, pole, steps);
        lemma_tk6_a_mix_by_channels(colour, pole, steps);
        lemma_fewer_steps_move_less(colour.red as int, steps, last);
        lemma_fewer_steps_move_less(colour.green as int, steps, last);
        lemma_fewer_steps_move_less(colour.blue as int, steps, last);
        lemma_hs7_luminance_rises(darkest, mixed);
        lemma_hs7_luminance_rises(mixed, lightest);
        lemma_contrasts_are(mixed, backs[at], need);
    }
    lemma_steps_passed(colour, backs, need, 0, last + 1);
}

/// HC-2 to HC-4. Whether two greys have a contrast, over HS-7's linear
/// values.
spec fn spec_greys_have(fore: int, back: int, need: Contrast) -> bool {
    let one = spec_linear(fore) + 500;
    let other = spec_linear(back) + 500;
    match need {
        Contrast::Three => one >= 3 * other || other >= 3 * one,
        Contrast::FourAndAHalf => 2 * one >= 9 * other || 2 * other >= 9 * one,
        Contrast::Seven => one >= 7 * other || other >= 7 * one,
    }
}

/// HC-2 to HC-4. Where a grey is moved to: `found` after `steps` steps,
/// where the grey `backs[at]` has the contrast with neither mix of one step
/// fewer nor, when it is black that is mixed in, with the mix with white.
proof fn lemma_a_grey_is_moved(
    value: int,
    backs: Seq<int>,
    need: Contrast,
    at: int,
    pole: Pole,
    steps: int,
    found: int,
)
    requires
        0 <= value <= 255,
        0 <= at < backs.len(),
        forall|i: int| 0 <= i < backs.len() ==> 0 <= #[trigger] backs[i] <= 255,
        1 <= steps <= 255,
        !spec_greys_have(((256 - steps) * value + 127) / 255, backs[at], need),
        !spec_greys_have(((256 - steps) * value + 255 * (steps - 1) + 127) / 255, backs[at], need),
        pole is Black ==> !spec_greys_have(
            ((255 - steps) * value + 255 * steps + 127) / 255,
            backs[at],
            need,
        ),
        found == ((255 - steps) * value + (if pole is White {
            255 * steps
        } else {
            0
        }) + 127) / 255,
        forall|i: int| 0 <= i < backs.len() ==> spec_greys_have(found, #[trigger] backs[i], need),
    ensures
        spec_moved(spec_grey(value), backs.map_values(|back: int| spec_grey(back)), need)
            == spec_grey(found),
{
    let colour = spec_grey(value);
    let greys = backs.map_values(|back: int| spec_grey(back));
    lemma_tk6_a_grey_stays_a_grey(value, Pole::White, steps - 1);
    lemma_tk6_a_grey_stays_a_grey(value, Pole::Black, steps - 1);
    lemma_tk6_a_grey_stays_a_grey(value, Pole::White, steps);
    lemma_tk6_a_grey_stays_a_grey(value, Pole::Black, steps);
    lemma_greys_contrast(spec_mix_channel(value, Pole::White, steps - 1), backs[at], need);
    lemma_greys_contrast(spec_mix_channel(value, Pole::Black, steps - 1), backs[at], need);
    lemma_greys_contrast(spec_mix_channel(value, Pole::White, steps), backs[at], need);
    lemma_passed(colour, greys, need, at, steps - 1);
    lemma_tk8_a_step_of_the_search(colour, greys, need, steps);
    assert forall|i: int| 0 <= i < greys.len() implies spec_contrasts(
        spec_grey(found),
        #[trigger] greys[i],
        need,
    ) by {
        lemma_greys_contrast(found, backs[i], need);
    }
    // Black is taken only where white does not do with as many steps.
    assert(pole is Black ==> !spec_contrasts(
        spec_mix(colour, Pole::White, steps),
        greys[at],
        need,
    ));
}

/// HC-2. A colour that has the contrast stays.
proof fn lemma_what_reads_stays(colour: Rgb, backs: Seq<Rgb>, need: Contrast)
    requires
        forall|i: int| 0 <= i < backs.len() ==> spec_contrasts(colour, #[trigger] backs[i], need),
    ensures
        spec_moved(colour, backs, need) == colour,
{
    lemma_no_step_is_the_colour(colour);
    lemma_tk8_a_step_of_the_search(colour, backs, need, 0);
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
    lemma_tk6_a_grey_stays_a_grey(0, Pole::White, 170);
    lemma_tk6_a_grey_stays_a_grey(0x11, Pole::White, 170);
    lemma_tk6_a_grey_stays_a_grey(0x80, Pole::White, 170);
    lemma_tk6_a_grey_stays_a_grey(255, Pole::White, 170);
    lemma_tk6_a_grey_stays_a_grey(0, Pole::Black, 170);
    lemma_tk6_a_grey_stays_a_grey(0x11, Pole::Black, 170);
    lemma_tk6_a_grey_stays_a_grey(0x80, Pole::Black, 170);
    lemma_tk6_a_grey_stays_a_grey(255, Pole::Black, 170);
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
    let made = spec_mix(ground, spec_pole(mode), SHARE as int);
    let least = Rgb { red: 170, green: 170, blue: 170 };
    let most = Rgb { red: 85, green: 85, blue: 85 };
    lemma_a_third_is_left(ground, mode);
    lemma_hs7_linear_in_strengthened_schemes();
    lemma_hs7_the_luminance_by_channels(least);
    lemma_hs7_the_luminance_by_channels(most);
    match mode {
        ThemeMode::Light => lemma_hs7_luminance_rises(least, made),
        ThemeMode::Dark => lemma_hs7_luminance_rises(made, most),
    }
}

/// HC-5. Why a text and a line always have an answer: in a light scheme
/// black has 9.04:1 on the darkest ground there can be, and in a dark one
/// white has 7.45:1 on the lightest.
pub proof fn lemma_hc5_black_or_white_reads_on_the_grounds(grounds: Seq<Rgb>, mode: ThemeMode)
    ensures
        spec_reads_on(spec_against(mode), spec_grounds(grounds, mode), Contrast::Seven),
        spec_reads_on(spec_against(mode), spec_grounds(grounds, mode), Contrast::FourAndAHalf),
{
    let end = spec_against(mode);
    let made = spec_grounds(grounds, mode);
    lemma_hs7_luminance_lies_between_black_and_white(end);
    assert forall|j: int| 0 <= j < made.len() implies spec_has(end, #[trigger] made[j], 70)
        && spec_has(end, made[j], 45) by {
        lemma_hc1_a_ground_is_light_or_dark(grounds[j], mode);
    }
    lemma_reads_is_has(end, made, Contrast::Seven);
    lemma_reads_is_has(end, made, Contrast::FourAndAHalf);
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
    let end = spec_along(mode);
    let ground = spec_grounds(grounds, mode)[0];
    lemma_hs7_luminance_lies_between_black_and_white(ground);
    lemma_hc1_a_ground_is_light_or_dark(grounds[0], mode);
    assert forall|j: int| 0 <= j < fills.len() implies #[trigger] spec_has(end, fills[j], 70) by {
        assert(spec_has(fills[j], ground, 70));
        lemma_hs7_luminance_lies_between_black_and_white(fills[j]);
    }
    lemma_reads_is_has(end, fills, Contrast::Seven);
}

/// HC-2, in values: red on the lightest grounds there can be is read after
/// 181 steps to black. On `#aaaaaa` neither `#4b0000` nor `#ffb4b4` of the
/// step before has 7:1, nor has `#ffb5b5`.
proof fn lemma_red_in_values()
    ensures
        spec_moved(
            Rgb { red: 255, green: 0, blue: 0 },
            seq![spec_grey(0xaa), spec_grey(255)],
            Contrast::Seven,
        ) == (Rgb { red: 0x4a, green: 0, blue: 0 }),
{
    let red = Rgb { red: 255, green: 0, blue: 0 };
    let found = Rgb { red: 0x4a, green: 0, blue: 0 };
    let darkest = Rgb { red: 0x4b, green: 0, blue: 0 };
    let lightest = Rgb { red: 255, green: 0xb4, blue: 0xb4 };
    let other = Rgb { red: 255, green: 0xb5, blue: 0xb5 };
    let light = seq![spec_grey(0xaa), spec_grey(255)];
    lemma_tk6_a_mix_is_the_nearest(255, 180);
    lemma_tk6_a_mix_is_the_nearest(0, 180);
    lemma_tk6_a_mix_is_the_nearest(255, 181);
    lemma_tk6_a_mix_is_the_nearest(0, 181);
    lemma_tk6_a_mix_by_channels(red, Pole::White, 180);
    lemma_tk6_a_mix_by_channels(red, Pole::Black, 180);
    lemma_tk6_a_mix_by_channels(red, Pole::White, 181);
    lemma_tk6_a_mix_by_channels(red, Pole::Black, 181);
    lemma_hs7_linear_in_strengthened_schemes();
    lemma_hs7_the_luminance_by_channels(found);
    lemma_hs7_the_luminance_by_channels(darkest);
    lemma_hs7_the_luminance_by_channels(lightest);
    lemma_hs7_the_luminance_by_channels(other);
    lemma_hs7_the_luminance_by_channels(light[0]);
    lemma_hs7_the_luminance_by_channels(light[1]);
    lemma_contrasts_are(lightest, light[0], Contrast::Seven);
    lemma_contrasts_are(darkest, light[0], Contrast::Seven);
    lemma_contrasts_are(other, light[0], Contrast::Seven);
    lemma_contrasts_are(found, light[0], Contrast::Seven);
    lemma_contrasts_are(found, light[1], Contrast::Seven);
    lemma_passed(red, light, Contrast::Seven, 0, 180);
    lemma_tk8_a_step_of_the_search(red, light, Contrast::Seven, 181);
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
    let (light, dark) = (seq![0xaaint, 255], seq![0int, 0x55]);
    let greys = |backs: Seq<int>| backs.map_values(|back: int| spec_grey(back));
    lemma_hs7_linear_in_strengthened_schemes();
    // Of two grounds, the one nearer to the middle decides.
    lemma_a_grey_is_moved(0x88, light, Contrast::Seven, 0, Pole::Black, 195, 0x20);
    lemma_a_grey_is_moved(0x88, light, Contrast::FourAndAHalf, 0, Pole::Black, 136, 0x3f);
    lemma_a_grey_is_moved(0x88, seq![0x20int], Contrast::Seven, 0, Pole::White, 72, 0xaa);
    lemma_a_grey_is_moved(0x88, dark, Contrast::Seven, 1, Pole::White, 239, 0xf8);
    lemma_a_grey_is_moved(0x88, dark, Contrast::FourAndAHalf, 1, Pole::White, 139, 0xc9);
    lemma_a_grey_is_moved(0x88, seq![0xf8int], Contrast::Seven, 0, Pole::Black, 95, 0x55);
    assert(greys(light) =~= seq![spec_grey(0xaa), spec_grey(255)]);
    assert(greys(dark) =~= seq![spec_grey(0), spec_grey(0x55)]);
    assert(greys(seq![0x20int]) =~= seq![spec_grey(0x20)]);
    assert(greys(seq![0xf8int]) =~= seq![spec_grey(0xf8)]);
    lemma_greys_contrast(255, 0x20, Contrast::Seven);
    lemma_greys_contrast(0, 0xf8, Contrast::Seven);
    lemma_what_reads_stays(spec_grey(255), seq![spec_grey(0x20)], Contrast::Seven);
    lemma_what_reads_stays(spec_grey(0), seq![spec_grey(0xf8)], Contrast::Seven);
    lemma_red_in_values();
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
    let middle = Rgb { red: 0x77, green: 0x77, blue: 0x77 };
    let (white, black) = (
        Rgb { red: 255, green: 255, blue: 255 },
        Rgb { red: 0, green: 0, blue: 0 },
    );
    lemma_what_reads_stays(any, Seq::empty(), Contrast::Seven);
    lemma_no_step_is_the_colour(any);
    lemma_hs7_linear_in_strengthened_schemes();
    lemma_hs7_the_luminance_by_channels(middle);
    lemma_hs7_luminance_lies_between_black_and_white(middle);
    lemma_contrasts_are(white, middle, Contrast::Seven);
    lemma_contrasts_are(black, middle, Contrast::Seven);
    lemma_passed(any, seq![middle], Contrast::Seven, 0, 255);
    lemma_tk8_a_step_of_the_search(any, seq![middle], Contrast::Seven, 256);
}

} // verus!
