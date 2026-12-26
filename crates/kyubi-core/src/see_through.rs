// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! See-through surfaces: what a window is drawn with, how much of a colour
//! has to lie over something Kyubi does not control so that what is written
//! on it can be read, and the nearest colour that can be read there.
//!
//! Component 171 of [verification.md](../../../docs/verification.md),
//! properties TW-1 to TW-8, from D884, D883 and D885 and the plan
//! ([runtime-theming.md](../../../docs/plans/runtime-theming.md)).
//! The shell asks [`window_effect`] what to draw a window with, [`cover`]
//! how opaque a see-through surface has to be, and [`readable_through`] for
//! a colour that is not among the ones `cover` was asked for, such as the
//! system's accent colour.
//!
//! What lies behind may be any colour. The contrast and the mix are those of
//! [`crate::theme_lookup`] (TV-6 and TV-7), in integers.
use crate::rich_text::{Rgb, luminance};
#[cfg(verus_only)]
use crate::rich_text::{
    lemma_hs7_linear_under_see_through_surfaces, lemma_hs7_luminance_lies_between_black_and_white,
    lemma_hs7_luminance_rises, lemma_hs7_the_luminance_by_channels,
    lemma_hs7_the_next_colour_is_near,
};
#[cfg(verus_only)]
use crate::rich_text::{spec_linear, spec_luminance};
use crate::theme_lookup::{Contrast, Pole, contrasts, mix};
#[cfg(verus_only)]
use crate::theme_lookup::{
    lemma_contrasts_are, lemma_grey_between, lemma_greys_contrast, lemma_no_step_is_the_colour,
    lemma_tk6_a_grey_stays_a_grey, lemma_tk8_a_step_of_the_search, lemma_tk8_greys_in_values,
};
#[cfg(verus_only)]
use crate::theme_lookup::{
    spec_contrasts, spec_grey, spec_mix, spec_mix_channel, spec_readable, spec_readable_from,
    spec_reads_on,
};
use vstd::prelude::*;

verus! {

/// What a theme or the user asks a window to be drawn with (D884).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// One solid colour.
    Solid,
    /// The desktop's wallpaper, tinted (Mica).
    Wallpaper,
    /// What lies behind the window, blurred.
    Blur,
    /// Liquid Glass, which is drawn as a blur for now.
    Glass,
}

/// What the operating system says of its own setting for transparency.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Transparency {
    /// See-through windows are wanted.
    On,
    /// See-through windows are not wanted.
    Off,
    /// The system has no such setting, or it could not be read.
    Unknown,
}

/// What this system's windows can be drawn with, besides a solid colour.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Can {
    /// Whether it can draw the wallpaper.
    pub wallpaper: bool,
    /// Whether it can blur what lies behind.
    pub blur: bool,
}

/// What a window is drawn with.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Drawn {
    /// One solid colour.
    Solid,
    /// The desktop's wallpaper, tinted.
    Wallpaper,
    /// What lies behind the window, blurred.
    Blur,
}

/// A colour laid over something that Kyubi does not control.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Ground {
    /// The colour.
    pub colour: Rgb,
    /// How opaque it is, in percent. More than 100 counts as 100.
    pub cover: u8,
}

/// TW-1. What a window is drawn with: solid where that is wanted or anything
/// forbids another, and otherwise the nearest effect that the system can
/// draw. A wallpaper may become a blur, and neither a blur nor glass a
/// wallpaper.
pub closed spec fn spec_drawn(
    wanted: Effect,
    high_contrast: bool,
    transparency: Transparency,
    can: Can,
) -> Drawn {
    if high_contrast || transparency is Off {
        Drawn::Solid
    } else {
        match wanted {
            Effect::Solid => Drawn::Solid,
            Effect::Wallpaper => if can.wallpaper {
                Drawn::Wallpaper
            } else if can.blur {
                Drawn::Blur
            } else {
                Drawn::Solid
            },
            Effect::Blur | Effect::Glass => if can.blur {
                Drawn::Blur
            } else {
                Drawn::Solid
            },
        }
    }
}

/// TW-3. Whether a channel can be seen as `seen` where `percent` of `ground`
/// lie over `behind`: the mix of the two, rounded down or up.
pub closed spec fn spec_seen_channel(ground: u8, percent: int, behind: u8, seen: u8) -> bool {
    let hundredfold = percent * ground + (100 - percent) * behind;
    seen == hundredfold / 100 || seen == (hundredfold + 99) / 100
}

/// TW-3. Whether a colour can be seen where `percent` of `ground` lie over
/// `behind`. Each channel is rounded by itself.
pub closed spec fn spec_seen(ground: Rgb, percent: int, behind: Rgb, seen: Rgb) -> bool {
    &&& spec_seen_channel(ground.red, percent, behind.red, seen.red)
    &&& spec_seen_channel(ground.green, percent, behind.green, seen.green)
    &&& spec_seen_channel(ground.blue, percent, behind.blue, seen.blue)
}

/// TW-3, a second time: a channel as it can be seen lies less than one whole
/// step from the exact mix.
pub open spec fn spec_near(ground: u8, percent: int, behind: u8, seen: u8) -> bool {
    percent * ground + (100 - percent) * behind - 100 < 100 * seen < percent * ground + (100
        - percent) * behind + 100
}

/// TW-3, a second time: the same of a whole colour.
pub open spec fn spec_shows(ground: Rgb, percent: int, behind: Rgb, seen: Rgb) -> bool {
    &&& spec_near(ground.red, percent, behind.red, seen.red)
    &&& spec_near(ground.green, percent, behind.green, seen.green)
    &&& spec_near(ground.blue, percent, behind.blue, seen.blue)
}

/// TW-4. Whether an ink reads where `percent` of `ground` lie over something
/// unknown: it has the contrast on every colour that can be seen there,
/// whatever colour is behind.
pub closed spec fn spec_reads_over(ink: Rgb, ground: Rgb, percent: int, need: Contrast) -> bool {
    forall|behind: Rgb, seen: Rgb| #[trigger]
        spec_seen(ground, percent, behind, seen) ==> spec_contrasts(ink, seen, need)
}

/// TW-4. The darkest colour that can be seen: over black, rounded down.
pub closed spec fn spec_darkest(ground: Rgb, percent: int) -> Rgb {
    Rgb {
        red: (percent * ground.red / 100) as u8,
        green: (percent * ground.green / 100) as u8,
        blue: (percent * ground.blue / 100) as u8,
    }
}

/// TW-4. The lightest colour that can be seen: over white, rounded up.
pub closed spec fn spec_lightest(ground: Rgb, percent: int) -> Rgb {
    let channel = |c: u8| ((percent * c + (100 - percent) * 255 + 99) / 100) as u8;
    Rgb { red: channel(ground.red), green: channel(ground.green), blue: channel(ground.blue) }
}

/// TW-5. Whether every ink reads where `percent` of `ground` lie over
/// something unknown.
pub closed spec fn spec_all_read(
    ground: Rgb,
    inks: Seq<Rgb>,
    need: Contrast,
    percent: int,
) -> bool {
    forall|i: int|
        0 <= i < inks.len() ==> spec_reads_over(#[trigger] inks[i], ground, percent, need)
}

/// TW-5. The least cover from `percent` on under which every ink reads, and
/// 100 where there is none.
pub closed spec fn spec_cover_from(ground: Rgb, inks: Seq<Rgb>, need: Contrast, percent: int) -> int
    decreases 100 - percent,
{
    if percent >= 100 {
        100
    } else if spec_all_read(ground, inks, need, percent) {
        percent
    } else {
        spec_cover_from(ground, inks, need, percent + 1)
    }
}

/// TW-5. The cover for a surface that is wanted at `wanted` percent.
pub closed spec fn spec_cover(ground: Rgb, inks: Seq<Rgb>, need: Contrast, wanted: int) -> int {
    spec_cover_from(ground, inks, need, wanted)
}

/// TW-5, a second time: whether some ink cannot be read under this cover:
/// there is a colour behind and a rounding that hide it.
pub open spec fn spec_hides(ground: Rgb, inks: Seq<Rgb>, need: Contrast, percent: int) -> bool {
    exists|i: int, behind: Rgb, seen: Rgb|
        0 <= i < inks.len() && #[trigger] spec_shows(ground, percent, behind, seen)
            && !spec_contrasts(#[trigger] inks[i], seen, need)
}

/// TW-7. The cover of a ground, at most 100 percent.
pub open spec fn spec_percent(ground: Ground) -> int {
    if ground.cover <= 100 {
        ground.cover as int
    } else {
        100
    }
}

/// TW-7. Whether an ink reads on every ground, whatever is behind each.
pub closed spec fn spec_reads_through(ink: Rgb, grounds: Seq<Ground>, need: Contrast) -> bool {
    forall|i: int|
        0 <= i < grounds.len() ==> spec_reads_over(
            ink,
            (#[trigger] grounds[i]).colour,
            spec_percent(grounds[i]),
            need,
        )
}

/// TW-7. The first mix of at least `steps` steps that reads on every ground,
/// white before black.
pub closed spec fn spec_through_from(
    colour: Rgb,
    grounds: Seq<Ground>,
    need: Contrast,
    steps: int,
) -> Option<Rgb>
    decreases 256 - steps,
{
    if steps < 0 || steps > 255 {
        None
    } else if spec_reads_through(spec_mix(colour, Pole::White, steps), grounds, need) {
        Some(spec_mix(colour, Pole::White, steps))
    } else if spec_reads_through(spec_mix(colour, Pole::Black, steps), grounds, need) {
        Some(spec_mix(colour, Pole::Black, steps))
    } else {
        spec_through_from(colour, grounds, need, steps + 1)
    }
}

/// TW-7. The colour changed as little as it takes to be read on every
/// ground, or `None`.
pub closed spec fn spec_readable_through(
    colour: Rgb,
    grounds: Seq<Ground>,
    need: Contrast,
) -> Option<Rgb> {
    spec_through_from(colour, grounds, need, 0)
}

/// TW-7. The colours of the grounds, without their covers.
pub open spec fn spec_colours(grounds: Seq<Ground>) -> Seq<Rgb> {
    Seq::new(grounds.len(), |i: int| grounds[i].colour)
}

/// TW-4. Whether an ink has the contrast on the darkest and on the lightest
/// colour that can be seen and does not lie between them.
spec fn spec_reads_between(ink: Rgb, darkest: Rgb, lightest: Rgb, need: Contrast) -> bool {
    &&& spec_contrasts(ink, darkest, need)
    &&& spec_contrasts(ink, lightest, need)
    &&& spec_luminance(ink) <= spec_luminance(darkest) || spec_luminance(ink) >= spec_luminance(
        lightest,
    )
}

/// TW-4. Whether a colour lies between two others in every channel.
spec fn spec_within(seen: Rgb, darkest: Rgb, lightest: Rgb) -> bool {
    &&& darkest.red <= seen.red <= lightest.red
    &&& darkest.green <= seen.green <= lightest.green
    &&& darkest.blue <= seen.blue <= lightest.blue
}

/// TW-4. The colour `steps` steps on the way from the darkest to the
/// lightest, one step in each channel that has not arrived.
spec fn spec_on_the_way(darkest: Rgb, lightest: Rgb, steps: int) -> Rgb {
    let channel = |from: u8, to: u8|
        if from + steps <= to {
            (from + steps) as u8
        } else {
            to
        };
    Rgb {
        red: channel(darkest.red, lightest.red),
        green: channel(darkest.green, lightest.green),
        blue: channel(darkest.blue, lightest.blue),
    }
}

/// The darkest colour that can be seen (TW-4).
#[expect(
    clippy::cast_possible_truncation,
    reason = "at most a hundred hundredths of a value up to 255 are at most 255 (TW-4)"
)]
fn darkest(ground: Rgb, percent: u8) -> (r: Rgb)
    requires
        percent <= 100,
    ensures
        r == spec_darkest(ground, percent as int),
{
    let share = u32::from(percent);
    proof {
        lemma_shares(ground.red, percent as int, 0);
        lemma_shares(ground.green, percent as int, 0);
        lemma_shares(ground.blue, percent as int, 0);
    }
    Rgb {
        red: (share * u32::from(ground.red) / 100) as u8,
        green: (share * u32::from(ground.green) / 100) as u8,
        blue: (share * u32::from(ground.blue) / 100) as u8,
    }
}

/// The lightest colour that can be seen (TW-4).
#[expect(
    clippy::cast_possible_truncation,
    reason = "a mix of two values up to 255 is at most 255, rounded up as well (TW-4)"
)]
fn lightest(ground: Rgb, percent: u8) -> (r: Rgb)
    requires
        percent <= 100,
    ensures
        r == spec_lightest(ground, percent as int),
{
    let share = u32::from(percent);
    let white = (100 - share) * 255 + 99;
    proof {
        lemma_shares(ground.red, percent as int, 0);
        lemma_shares(ground.green, percent as int, 0);
        lemma_shares(ground.blue, percent as int, 0);
    }
    Rgb {
        red: ((share * u32::from(ground.red) + white) / 100) as u8,
        green: ((share * u32::from(ground.green) + white) / 100) as u8,
        blue: ((share * u32::from(ground.blue) + white) / 100) as u8,
    }
}

/// Whether an ink has the contrast on both ends and is not between them
/// (TW-4).
fn reads_between(ink: Rgb, darkest: Rgb, lightest: Rgb, need: Contrast) -> (r: bool)
    ensures
        r == spec_reads_between(ink, darkest, lightest, need),
{
    let own = luminance(ink);
    (own <= luminance(darkest) || own >= luminance(lightest)) && contrasts(ink, darkest, need)
        && contrasts(ink, lightest, need)
}

/// Whether every ink reads under a cover (TW-5).
fn all_read(ground: Rgb, inks: &[Rgb], need: Contrast, percent: u8) -> (r: bool)
    requires
        percent <= 100,
    ensures
        r == spec_all_read(ground, inks@, need, percent as int),
{
    let dark = darkest(ground, percent);
    let light = lightest(ground, percent);
    let mut at = 0;
    while at < inks.len()
        invariant
            at <= inks@.len(),
            percent <= 100,
            dark == spec_darkest(ground, percent as int),
            light == spec_lightest(ground, percent as int),
            forall|i: int|
                0 <= i < at ==> spec_reads_over(#[trigger] inks@[i], ground, percent as int, need),
        decreases inks@.len() - at,
    {
        proof {
            lemma_tw4_black_and_white_decide(inks@[at as int], ground, percent as int, need);
        }
        if !reads_between(inks[at], dark, light, need) {
            return false;
        }
        at += 1;
    }
    true
}

/// Whether an ink reads on every ground (TW-7).
fn reads_through(ink: Rgb, grounds: &[Ground], need: Contrast) -> (r: bool)
    ensures
        r == spec_reads_through(ink, grounds@, need),
{
    let mut at = 0;
    while at < grounds.len()
        invariant
            at <= grounds@.len(),
            forall|i: int|
                0 <= i < at ==> spec_reads_over(
                    ink,
                    (#[trigger] grounds@[i]).colour,
                    spec_percent(grounds@[i]),
                    need,
                ),
        decreases grounds@.len() - at,
    {
        let ground = grounds[at];
        let percent = if ground.cover <= 100 {
            ground.cover
        } else {
            100
        };
        proof {
            lemma_tw4_black_and_white_decide(ink, ground.colour, percent as int, need);
        }
        if !reads_between(
            ink,
            darkest(ground.colour, percent),
            lightest(ground.colour, percent),
            need,
        ) {
            return false;
        }
        at += 1;
    }
    true
}

/// Decides what a window is drawn with. `wanted` is what the theme or the
/// user asks for, `high_contrast` whether the colour scheme in use is one of
/// high contrast, `transparency` what the operating system says of its own
/// setting, and `can` what its windows can be drawn with.
///
/// - TW-1: solid where solid is wanted, in high contrast and where the
///   system's transparency is off. Otherwise a wallpaper where the system
///   has it, else a blur where it has that, else solid; and for a blur or
///   glass a blur where it has that, else solid.
/// - TW-2: so what is drawn is always something the system can draw, and a
///   setting that is unknown forbids nothing.
/// - TW-8: the function has no precondition and never panics.
pub fn window_effect(
    wanted: Effect,
    high_contrast: bool,
    transparency: Transparency,
    can: Can,
) -> (r: Drawn)
    ensures
        r == spec_drawn(wanted, high_contrast, transparency, can),
        // TW-1 and TW-2, a second time, by what is drawn.
        r is Wallpaper <==> wanted is Wallpaper && !high_contrast && !(transparency is Off)
            && can.wallpaper,
        r is Blur <==> !high_contrast && !(transparency is Off) && can.blur && (wanted is Blur
            || wanted is Glass || (wanted is Wallpaper && !can.wallpaper)),
        // TW-2. What forbids it.
        wanted is Solid ==> r is Solid,
        high_contrast ==> r is Solid,
        transparency is Off ==> r is Solid,
        // TW-2. Only what the system can draw.
        !can.wallpaper && !can.blur ==> r is Solid,
{
    if high_contrast || matches!(transparency, Transparency::Off) {
        return Drawn::Solid;
    }
    match wanted {
        Effect::Solid => Drawn::Solid,
        Effect::Wallpaper if can.wallpaper => Drawn::Wallpaper,
        Effect::Wallpaper | Effect::Blur | Effect::Glass => {
            if can.blur {
                Drawn::Blur
            } else {
                Drawn::Solid
            }
        },
    }
}

/// Finds how opaque a colour has to be, in percent, where it is laid over
/// something that Kyubi does not control: the desktop behind the window, a
/// picture or a grain. `ground` is that colour, `inks` the colours of what
/// is written and drawn on it, `need` the contrast that each of them has to
/// have, and `wanted` how opaque the theme or the user wants it.
///
/// - TW-3: where `p` percent of the ground lie over a colour, each channel
///   is seen as `(p * ground + (100 - p) * behind) / 100`, rounded down or
///   up.
/// - TW-4: an ink is readable at a cover when it has the contrast on every
///   colour that can be seen there, whatever colour is behind. It is not
///   enough that it has it over black and over white: an ink between the two
///   in luminance is hidden by a colour like its own.
/// - TW-5: the answer is the least cover, from `wanted` up, at which every
///   ink is readable, and 100 where there is none. Where every ink can be
///   read on the ground itself, every ink can be read at the answer. Where
///   one cannot, the answer is 100. Without an ink it is `wanted`. A
///   `wanted` of more than 100 counts as 100.
/// - TW-6: at every greater cover the inks are readable as well.
/// - TW-8: the function has no precondition and never panics.
pub fn cover(ground: Rgb, inks: &[Rgb], need: Contrast, wanted: u8) -> (r: u8)
    ensures
        r as int == spec_cover(ground, inks@, need, wanted as int),
        // TW-5. Never less opaque than wanted, and never more than 100.
        r <= 100,
        wanted <= 100 ==> wanted <= r,
        wanted > 100 ==> r == 100,
        // TW-4 and TW-5, a second time, in numbers: whatever is behind and
        // however it is rounded, every ink has the contrast on what is seen.
        r < 100 || (forall|i: int|
            0 <= i < inks@.len() ==> spec_contrasts(#[trigger] inks@[i], ground, need)) ==> forall|
            i: int,
            behind: Rgb,
            seen: Rgb,
        |
            0 <= i < inks@.len() && #[trigger] spec_shows(ground, r as int, behind, seen)
                ==> spec_contrasts(#[trigger] inks@[i], seen, need),
        // TW-5, a second time: a lower cover would leave an ink that some
        // colour behind can hide.
        forall|less: int| wanted <= less < r ==> #[trigger] spec_hides(ground, inks@, need, less),
        // TW-5. An ink that cannot be read on the ground itself.
        (exists|i: int| 0 <= i < inks@.len() && !spec_contrasts(#[trigger] inks@[i], ground, need))
            ==> r == 100,
        // TW-5. No ink.
        inks@.len() == 0 && wanted <= 100 ==> r == wanted,
{
    let mut percent = wanted;
    proof {
        lemma_cover_from(ground, inks@, need, wanted as int);
        lemma_what_a_cover_does(ground, inks@, need, wanted as int);
    }
    while percent < 100 && !all_read(ground, inks, need, percent)
        invariant
            wanted <= 100 ==> percent <= 100,
            wanted > 100 ==> percent == wanted,
            spec_cover_from(ground, inks@, need, wanted as int) == spec_cover_from(
                ground,
                inks@,
                need,
                percent as int,
            ),
        decreases 100 - percent,
    {
        percent += 1;
    }
    if percent < 100 {
        percent
    } else {
        100
    }
}

/// Makes a colour readable on grounds that are laid over something Kyubi
/// does not control: the colour itself where it can be read on every ground,
/// whatever is behind, and otherwise the mix with white or with black that
/// can after the fewest steps of 1/255.
///
/// - TW-7: this is [`crate::theme_lookup::readable`] (TV-8), asked of every
///   colour that can be seen on each ground at its cover (TW-3, TW-4). A
///   colour that can be read is not changed; with as many steps either way
///   it is white that is mixed in; and the answer is `None` exactly when no
///   mix can be read. Grounds that are all solid give the answer of
///   `readable` for their colours. Without a ground the colour is not
///   changed. A cover of more than 100 counts as 100.
/// - TW-8: the function has no precondition and never panics.
pub fn readable_through(colour: Rgb, grounds: &[Ground], need: Contrast) -> (r: Option<Rgb>)
    ensures
        r == spec_readable_through(colour, grounds@, need),
        // TW-7, a second time, in numbers: whatever is behind and however it
        // is rounded, what is answered has the contrast on what is seen.
        r matches Some(found) ==> forall|i: int, behind: Rgb, seen: Rgb|
            0 <= i < grounds@.len() && #[trigger] spec_shows(
                (#[trigger] grounds@[i]).colour,
                spec_percent(grounds@[i]),
                behind,
                seen,
            ) ==> spec_contrasts(found, seen, need),
        // TW-7, a second time: no mix with fewer steps can be read, nor the
        // mix with white of as many when it is black that was mixed in.
        r matches Some(found) ==> exists|steps: int|
            {
                &&& 0 <= steps <= 255
                &&& found == #[trigger] spec_mix(colour, Pole::White, steps) || (found == spec_mix(
                    colour,
                    Pole::Black,
                    steps,
                ) && !spec_reads_through(spec_mix(colour, Pole::White, steps), grounds@, need))
                &&& forall|fewer: int, pole: Pole|
                    0 <= fewer < steps ==> !spec_reads_through(
                        #[trigger] spec_mix(colour, pole, fewer),
                        grounds@,
                        need,
                    )
            },
        // TW-7. Nothing exactly when no mix can be read.
        r is None <==> forall|steps: int, pole: Pole|
            0 <= steps <= 255 ==> !spec_reads_through(
                #[trigger] spec_mix(colour, pole, steps),
                grounds@,
                need,
            ),
        // TW-7. A colour that can be read is not changed.
        spec_reads_through(colour, grounds@, need) ==> r == Some(colour),
        // TW-7. Solid grounds are `readable`'s backgrounds.
        (forall|i: int| 0 <= i < grounds@.len() ==> (#[trigger] grounds@[i]).cover >= 100) ==> r
            == spec_readable(colour, spec_colours(grounds@), need),
{
    let mut steps: u32 = 0;
    proof {
        lemma_what_is_found(colour, grounds@, need);
    }
    while steps <= 255
        invariant
            steps <= 256,
            spec_readable_through(colour, grounds@, need) == spec_through_from(
                colour,
                grounds@,
                need,
                steps as int,
            ),
            forall|fewer: int, pole: Pole|
                0 <= fewer < steps ==> !spec_reads_through(
                    #[trigger] spec_mix(colour, pole, fewer),
                    grounds@,
                    need,
                ),
        decreases 256 - steps,
    {
        proof {
            lemma_what_is_found(colour, grounds@, need);
        }
        let light = mix(colour, Pole::White, steps);
        if reads_through(light, grounds, need) {
            return Some(light);
        }
        let dark = mix(colour, Pole::Black, steps);
        if reads_through(dark, grounds, need) {
            return Some(dark);
        }
        steps += 1;
    }
    None
}

/// TW-3. The products of the mix of a channel, and what bounds them.
proof fn lemma_shares(ground: u8, percent: int, behind: u8)
    requires
        0 <= percent <= 100,
    ensures
        0 <= percent * ground <= 100 * ground,
        0 <= (100 - percent) * behind <= (100 - percent) * 255,
        percent * ground + (100 - percent) * 255 <= 25_500,
{
    assert(0 <= percent * ground <= 100 * ground && percent * ground <= percent * 255)
        by (nonlinear_arith)
        requires
            0 <= percent <= 100,
            0 <= ground <= 255,
    ;
    assert(0 <= (100 - percent) * behind <= (100 - percent) * 255) by (nonlinear_arith)
        requires
            0 <= percent <= 100,
            0 <= behind <= 255,
    ;
}

/// TW-4. A channel can be seen as every value between its darkest and its
/// lightest, and `behind` is what to lay it over.
proof fn lemma_channel_reached(ground: u8, percent: int, seen: u8) -> (behind: u8)
    requires
        0 <= percent <= 100,
        percent * ground / 100 <= seen <= (percent * ground + (100 - percent) * 255 + 99) / 100,
    ensures
        spec_seen_channel(ground, percent, behind, seen),
{
    let share = percent * ground;
    let rest = 100 - percent;
    if 100 * seen <= share {
        0
    } else if share + rest * 255 < 100 * seen {
        255
    } else {
        let short = 100 * seen - share;
        let behind = (short + rest - 1) / rest;
        assert(short <= rest * behind < short + rest && 0 <= behind <= 255) by (nonlinear_arith)
            requires
                rest > 0,
                0 < short <= rest * 255,
                behind == (short + rest - 1) / rest,
        ;
        behind as u8
    }
}

/// TW-4. The colours that can be seen are those between the darkest and the
/// lightest in every channel.
proof fn lemma_what_can_be_seen(ground: Rgb, percent: int, seen: Rgb)
    requires
        0 <= percent <= 100,
    ensures
        spec_within(seen, spec_darkest(ground, percent), spec_lightest(ground, percent))
            <==> exists|behind: Rgb| #[trigger] spec_seen(ground, percent, behind, seen),
{
    let darkest = spec_darkest(ground, percent);
    let lightest = spec_lightest(ground, percent);
    lemma_shares(ground.red, percent, 0);
    lemma_shares(ground.green, percent, 0);
    lemma_shares(ground.blue, percent, 0);
    if spec_within(seen, darkest, lightest) {
        let red = lemma_channel_reached(ground.red, percent, seen.red);
        let green = lemma_channel_reached(ground.green, percent, seen.green);
        let blue = lemma_channel_reached(ground.blue, percent, seen.blue);
        assert(spec_seen(ground, percent, Rgb { red, green, blue }, seen));
    }
    if exists|behind: Rgb| #[trigger] spec_seen(ground, percent, behind, seen) {
        let behind = choose|behind: Rgb| #[trigger] spec_seen(ground, percent, behind, seen);
        lemma_shares(ground.red, percent, behind.red);
        lemma_shares(ground.green, percent, behind.green);
        lemma_shares(ground.blue, percent, behind.blue);
    }
}

/// TW-4. The darkest colour is no lighter than the lightest in any channel.
proof fn lemma_the_ends_are_in_order(ground: Rgb, percent: int)
    requires
        0 <= percent <= 100,
    ensures
        ({
            let darkest = spec_darkest(ground, percent);
            let lightest = spec_lightest(ground, percent);
            spec_within(darkest, darkest, lightest) && spec_within(lightest, darkest, lightest)
        }),
{
    lemma_shares(ground.red, percent, 0);
    lemma_shares(ground.green, percent, 0);
    lemma_shares(ground.blue, percent, 0);
}

/// TW-4. An ink that has the contrast on both ends and is not between them
/// has it on every colour that is.
proof fn lemma_beside_the_two(ink: Rgb, darkest: Rgb, lightest: Rgb, need: Contrast, seen: Rgb)
    requires
        spec_reads_between(ink, darkest, lightest, need),
        spec_within(seen, darkest, lightest),
    ensures
        spec_contrasts(ink, seen, need),
{
    lemma_hs7_luminance_rises(darkest, seen);
    lemma_hs7_luminance_rises(seen, lightest);
    lemma_contrasts_are(ink, darkest, need);
    lemma_contrasts_are(ink, seen, need);
    lemma_contrasts_are(ink, lightest, need);
}

/// TW-4. An ink that is lighter than the darkest colour and has the contrast
/// on every colour on the way to the lightest stays the lighter one: no step
/// is long enough for it to change sides.
proof fn lemma_no_step_changes_sides(
    ink: Rgb,
    darkest: Rgb,
    lightest: Rgb,
    need: Contrast,
    steps: int,
)
    requires
        spec_within(darkest, darkest, lightest),
        forall|seen: Rgb| #[trigger]
            spec_within(seen, darkest, lightest) ==> spec_contrasts(ink, seen, need),
        spec_luminance(ink) >= spec_luminance(darkest),
        0 <= steps,
    ensures
        spec_luminance(ink) >= spec_luminance(spec_on_the_way(darkest, lightest, steps)),
    decreases steps,
{
    if steps > 0 {
        lemma_no_step_changes_sides(ink, darkest, lightest, need, steps - 1);
        let before = spec_on_the_way(darkest, lightest, steps - 1);
        let after = spec_on_the_way(darkest, lightest, steps);
        assert(spec_within(before, darkest, lightest));
        lemma_hs7_the_next_colour_is_near(before, after);
        lemma_hs7_luminance_lies_between_black_and_white(before);
        lemma_contrasts_are(ink, before, need);
    }
}

/// TW-6. Under more cover a channel has no darker darkest and no lighter
/// lightest value.
proof fn lemma_more_cover_shows_less(ground: u8, percent: int, more: int)
    requires
        0 <= percent <= more <= 100,
    ensures
        0 <= percent * ground <= more * ground,
        more * ground + (100 - more) * 255 <= percent * ground + (100 - percent) * 255 <= 25_500,
{
    lemma_shares(ground, percent, 0);
    assert(percent * ground <= more * ground && (more - percent) * ground <= (more - percent) * 255)
        by (nonlinear_arith)
        requires
            0 <= percent <= more,
            0 <= ground <= 255,
    ;
    assert((more - percent) * ground == more * ground - percent * ground) by (nonlinear_arith);
}

/// TW-3. The two ways to say what can be seen are the same, for every
/// colour.
proof fn lemma_seen_is_shown()
    ensures
        forall|ground: Rgb, percent: int, behind: Rgb, seen: Rgb| #[trigger]
            spec_shows(ground, percent, behind, seen) <==> spec_seen(ground, percent, behind, seen),
{
}

/// TW-3. A solid ground is all that can be seen.
proof fn lemma_solid_is_itself(ink: Rgb, ground: Rgb, need: Contrast)
    ensures
        spec_reads_over(ink, ground, 100, need) <==> spec_contrasts(ink, ground, need),
{
    assert(spec_seen(ground, 100, ground, ground));
}

/// TW-5. The search for a cover ends on the least one from `percent` on
/// under which every ink reads, or on 100.
proof fn lemma_cover_from(ground: Rgb, inks: Seq<Rgb>, need: Contrast, percent: int)
    ensures
        ({
            let found = spec_cover_from(ground, inks, need, percent);
            &&& found <= 100
            &&& percent <= 100 ==> percent <= found
            &&& percent > 100 ==> found == 100
            &&& found < 100 ==> spec_all_read(ground, inks, need, found)
            &&& forall|less: int|
                percent <= less < found ==> !#[trigger] spec_all_read(ground, inks, need, less)
        }),
    decreases 100 - percent,
{
    if percent < 100 && !spec_all_read(ground, inks, need, percent) {
        lemma_cover_from(ground, inks, need, percent + 1);
    }
}

/// TW-5. What the cover found does, in the words of `cover`'s contract.
proof fn lemma_what_a_cover_does(ground: Rgb, inks: Seq<Rgb>, need: Contrast, wanted: int)
    requires
        0 <= wanted,
    ensures
        ({
            let found = spec_cover_from(ground, inks, need, wanted);
            &&& found < 100 || (forall|i: int|
                0 <= i < inks.len() ==> spec_contrasts(#[trigger] inks[i], ground, need))
                ==> spec_all_read(ground, inks, need, found)
            &&& found < 100 ==> forall|i: int|
                0 <= i < inks.len() ==> spec_contrasts(#[trigger] inks[i], ground, need)
            &&& forall|less: int|
                wanted <= less < found ==> #[trigger] spec_hides(ground, inks, need, less)
            &&& forall|i: int, behind: Rgb, seen: Rgb|
                spec_all_read(ground, inks, need, found) && 0 <= i < inks.len()
                    && #[trigger] spec_shows(ground, found, behind, seen) ==> spec_contrasts(
                    #[trigger] inks[i],
                    seen,
                    need,
                )
            &&& inks.len() == 0 && wanted <= 100 ==> found == wanted
        }),
{
    lemma_cover_from(ground, inks, need, wanted);
    lemma_seen_is_shown();
    let found = spec_cover_from(ground, inks, need, wanted);
    assert forall|i: int| 0 <= i < inks.len() implies (spec_reads_over(
        #[trigger] inks[i],
        ground,
        100,
        need,
    ) <==> spec_contrasts(inks[i], ground, need)) by {
        lemma_solid_is_itself(inks[i], ground, need);
    }
    if found < 100 {
        lemma_tw6_more_cover_never_hurts(ground, inks, need, found, 100);
    }
    assert forall|less: int| wanted <= less < found implies #[trigger] spec_hides(
        ground,
        inks,
        need,
        less,
    ) by {
        assert(!spec_all_read(ground, inks, need, less));
        let i = choose|i: int|
            0 <= i < inks.len() && !spec_reads_over(#[trigger] inks[i], ground, less, need);
        let (behind, seen) = choose|behind: Rgb, seen: Rgb| #[trigger]
            spec_seen(ground, less, behind, seen) && !spec_contrasts(inks[i], seen, need);
        assert(spec_shows(ground, less, behind, seen));
    }
}

/// TW-5. The cover is the first one that is enough: none can do with less
/// where the one before it is not (TW-6).
proof fn lemma_the_first_that_is_enough(
    ground: Rgb,
    inks: Seq<Rgb>,
    need: Contrast,
    from: int,
    found: int,
)
    requires
        0 <= from <= found <= 100,
        from < found ==> !spec_all_read(ground, inks, need, found - 1),
        found < 100 ==> spec_all_read(ground, inks, need, found),
    ensures
        spec_cover(ground, inks, need, from) == found,
{
    lemma_cover_from(ground, inks, need, from);
    let answer = spec_cover_from(ground, inks, need, from);
    if answer < found {
        lemma_tw6_more_cover_never_hurts(ground, inks, need, answer, found - 1);
    }
}

/// TW-7. Solid grounds are asked as backgrounds are (TV-8).
proof fn lemma_solid_grounds(colour: Rgb, grounds: Seq<Ground>, need: Contrast, steps: int)
    requires
        forall|i: int| 0 <= i < grounds.len() ==> (#[trigger] grounds[i]).cover >= 100,
    ensures
        spec_through_from(colour, grounds, need, steps) == spec_readable_from(
            colour,
            spec_colours(grounds),
            need,
            steps,
        ),
    decreases 256 - steps,
{
    let backs = spec_colours(grounds);
    lemma_tk8_a_step_of_the_search(colour, backs, need, steps);
    assert forall|ink: Rgb| #[trigger]
        spec_reads_through(ink, grounds, need) <==> spec_reads_on(ink, backs, need) by {
        assert forall|i: int| 0 <= i < grounds.len() implies (spec_reads_over(
            ink,
            (#[trigger] grounds[i]).colour,
            spec_percent(grounds[i]),
            need,
        ) <==> spec_contrasts(ink, backs[i], need)) by {
            lemma_solid_is_itself(ink, grounds[i].colour, need);
        }
    }
    if 0 <= steps <= 255 {
        lemma_solid_grounds(colour, grounds, need, steps + 1);
    }
}

/// TW-7. What `readable_through` answers with: a colour that can be read has
/// the contrast on all that is seen, no step is the colour itself, and solid
/// grounds are backgrounds.
proof fn lemma_what_is_found(colour: Rgb, grounds: Seq<Ground>, need: Contrast)
    ensures
        forall|pole: Pole| #[trigger] spec_mix(colour, pole, 0) == colour,
        forall|found: Rgb, i: int, behind: Rgb, seen: Rgb|
            spec_reads_through(found, grounds, need) && 0 <= i < grounds.len()
                && #[trigger] spec_shows(
                (#[trigger] grounds[i]).colour,
                spec_percent(grounds[i]),
                behind,
                seen,
            ) ==> #[trigger] spec_contrasts(found, seen, need),
        (forall|i: int| 0 <= i < grounds.len() ==> (#[trigger] grounds[i]).cover >= 100)
            ==> spec_readable_through(colour, grounds, need) == spec_readable(
            colour,
            spec_colours(grounds),
            need,
        ),
{
    lemma_no_step_is_the_colour(colour);
    lemma_seen_is_shown();
    if forall|i: int| 0 <= i < grounds.len() ==> (#[trigger] grounds[i]).cover >= 100 {
        lemma_solid_grounds(colour, grounds, need, 0);
        lemma_tk8_a_step_of_the_search(colour, spec_colours(grounds), need, 0);
    }
}

/// TW-7. Steps at which neither mix can be read are passed over.
proof fn lemma_steps_passed(colour: Rgb, grounds: Seq<Ground>, need: Contrast, from: int, to: int)
    requires
        0 <= from <= to <= 256,
        forall|steps: int, pole: Pole|
            from <= steps < to ==> !spec_reads_through(
                #[trigger] spec_mix(colour, pole, steps),
                grounds,
                need,
            ),
    ensures
        spec_through_from(colour, grounds, need, from) == spec_through_from(
            colour,
            grounds,
            need,
            to,
        ),
    decreases to - from,
{
    if from < to {
        lemma_steps_passed(colour, grounds, need, from + 1, to);
    }
}

/// TW-7. Whether some ground hides a grey.
spec fn spec_hidden(grey: int, grounds: Seq<Ground>, need: Contrast) -> bool {
    !spec_reads_through(spec_grey(grey), grounds, need)
}

/// TW-4. Greys from `from` to `to` are hidden where a grey `end` can be
/// seen that neither of the two has the contrast on.
proof fn lemma_greys_hidden(
    grounds: Seq<Ground>,
    at: int,
    need: Contrast,
    end: int,
    from: int,
    to: int,
)
    requires
        0 <= at < grounds.len(),
        0 <= end <= 255,
        0 <= from <= to <= 255,
        spec_grey(end) == spec_darkest(grounds[at].colour, spec_percent(grounds[at])) || spec_grey(
            end,
        ) == spec_lightest(grounds[at].colour, spec_percent(grounds[at])),
        !spec_contrasts(spec_grey(from), spec_grey(end), need),
        !spec_contrasts(spec_grey(to), spec_grey(end), need),
    ensures
        forall|grey: int| from <= grey <= to ==> #[trigger] spec_hidden(grey, grounds, need),
{
    let ground = grounds[at];
    assert forall|grey: int| from <= grey <= to implies #[trigger] spec_hidden(
        grey,
        grounds,
        need,
    ) by {
        lemma_grey_between(from, grey, to, end, need);
        lemma_tw4_black_and_white_decide(
            spec_grey(grey),
            ground.colour,
            spec_percent(ground),
            need,
        );
    }
}

/// TW-7. The steps up to `to` of a grey are passed over, when each of their
/// mixes is hidden.
proof fn lemma_greys_passed(
    value: int,
    grounds: Seq<Ground>,
    need: Contrast,
    from: int,
    to: int,
    steps: int,
)
    requires
        0 <= from <= value <= to <= 255,
        0 <= steps <= 256,
        forall|grey: int| from <= grey <= to ==> #[trigger] spec_hidden(grey, grounds, need),
        steps > 0 ==> from <= spec_mix_channel(value, Pole::Black, steps - 1),
        steps > 0 ==> spec_mix_channel(value, Pole::White, steps - 1) <= to,
    ensures
        spec_readable_through(spec_grey(value), grounds, need) == spec_through_from(
            spec_grey(value),
            grounds,
            need,
            steps,
        ),
{
    assert forall|fewer: int, pole: Pole| 0 <= fewer < steps implies !spec_reads_through(
        #[trigger] spec_mix(spec_grey(value), pole, fewer),
        grounds,
        need,
    ) by {
        lemma_tk6_a_grey_stays_a_grey(value, pole, fewer);
        lemma_tk6_a_grey_stays_a_grey(value, pole, steps - 1);
        assert((steps - 1 - fewer) * value >= 0 && (steps - 1 - fewer) * (255 - value) >= 0)
            by (nonlinear_arith)
            requires
                fewer < steps,
                0 <= value <= 255,
        ;
        assert((255 - fewer) * value - (255 - (steps - 1)) * value == (steps - 1 - fewer) * value)
            by (nonlinear_arith);
        assert((steps - 1 - fewer) * (255 - value) == (steps - 1 - fewer) * 255 - (steps - 1
            - fewer) * value) by (nonlinear_arith);
        assert(spec_hidden(spec_mix_channel(value, pole, fewer), grounds, need));
    }
    lemma_steps_passed(spec_grey(value), grounds, need, 0, steps);
}

/// TW-4. A grey reads on a grey ground when it has the contrast at both
/// ends and does not lie between them.
proof fn lemma_a_grey_reads(grey: int, ground: Ground, need: Contrast, darkest: int, lightest: int)
    requires
        0 <= darkest <= lightest <= 255,
        0 <= grey <= darkest || lightest <= grey <= 255,
        spec_grey(darkest) == spec_darkest(ground.colour, spec_percent(ground)),
        spec_grey(lightest) == spec_lightest(ground.colour, spec_percent(ground)),
        spec_contrasts(spec_grey(grey), spec_grey(darkest), need),
        spec_contrasts(spec_grey(grey), spec_grey(lightest), need),
    ensures
        spec_reads_through(spec_grey(grey), seq![ground], need),
{
    lemma_tw4_black_and_white_decide(spec_grey(grey), ground.colour, spec_percent(ground), need);
    if grey <= darkest {
        lemma_hs7_luminance_rises(spec_grey(grey), spec_grey(darkest));
    } else {
        lemma_hs7_luminance_rises(spec_grey(lightest), spec_grey(grey));
    }
}

/// TW-1, in values: the plan's table. Windows from build 22621 has both,
/// from build 17763 the blur, as macOS and a Wayland desktop with the
/// protocol have, and another desktop has neither.
pub proof fn lemma_tw1_the_plans_table()
    ensures
        ({
            let new_windows = Can { wallpaper: true, blur: true };
            let blur_alone = Can { wallpaper: false, blur: true };
            let neither = Can { wallpaper: false, blur: false };
            let drawn = |wanted: Effect, can: Can| spec_drawn(wanted, false, Transparency::On, can);
            &&& drawn(Effect::Solid, new_windows) is Solid
            &&& drawn(Effect::Wallpaper, new_windows) is Wallpaper
            &&& drawn(Effect::Blur, new_windows) is Blur
            &&& drawn(Effect::Glass, new_windows) is Blur
            &&& drawn(Effect::Solid, blur_alone) is Solid
            &&& drawn(Effect::Wallpaper, blur_alone) is Blur
            &&& drawn(Effect::Blur, blur_alone) is Blur
            &&& drawn(Effect::Glass, blur_alone) is Blur
            &&& drawn(Effect::Wallpaper, neither) is Solid
            &&& drawn(Effect::Blur, neither) is Solid
            &&& drawn(
                Effect::Glass,
                neither,
            ) is Solid
            // A system that says nothing of transparency is as one that has
            // it on.
            &&& spec_drawn(
                Effect::Wallpaper,
                false,
                Transparency::Unknown,
                new_windows,
            ) is Wallpaper
            &&& spec_drawn(Effect::Blur, false, Transparency::Unknown, blur_alone) is Blur
            &&& spec_drawn(Effect::Wallpaper, false, Transparency::Off, new_windows) is Solid
            &&& spec_drawn(Effect::Wallpaper, true, Transparency::On, new_windows) is Solid
        }),
{
}

/// TW-3. The two ways to say what can be seen are the same.
pub proof fn lemma_tw3_seen_is_less_than_a_step_away(
    ground: Rgb,
    percent: int,
    behind: Rgb,
    seen: Rgb,
)
    ensures
        spec_seen(ground, percent, behind, seen) <==> spec_shows(ground, percent, behind, seen),
{
}

/// TW-3, in values. 82 percent of 22 over black are 18.04 and over white
/// 63.94, so 18 or 19 and 63 or 64; half of 50 and of 100 are 75 and nothing
/// else; a cover of 100 shows the ground alone, and one of 0 what is behind.
pub proof fn lemma_tw3_seen_in_values(seen: u8, any: u8, other: u8)
    ensures
        spec_seen_channel(22, 82, 0, seen) <==> seen == 18 || seen == 19,
        spec_seen_channel(22, 82, 255, seen) <==> seen == 63 || seen == 64,
        spec_seen_channel(50, 50, 100, seen) <==> seen == 75,
        spec_seen_channel(any, 100, other, seen) <==> seen == any,
        spec_seen_channel(any, 0, other, seen) <==> seen == other,
{
}

/// TW-4. An ink reads whatever is behind exactly when it has the contrast on
/// the darkest and on the lightest colour that can be seen and is no lighter
/// than the one, or no darker than the other. An ink between the two is
/// hidden by some colour behind.
pub proof fn lemma_tw4_black_and_white_decide(ink: Rgb, ground: Rgb, percent: int, need: Contrast)
    requires
        0 <= percent <= 100,
    ensures
        spec_reads_over(ink, ground, percent, need) <==> ({
            let darkest = spec_darkest(ground, percent);
            let lightest = spec_lightest(ground, percent);
            &&& spec_contrasts(ink, darkest, need)
            &&& spec_contrasts(ink, lightest, need)
            &&& spec_luminance(ink) <= spec_luminance(darkest) || spec_luminance(ink)
                >= spec_luminance(lightest)
        }),
{
    let darkest = spec_darkest(ground, percent);
    let lightest = spec_lightest(ground, percent);
    lemma_the_ends_are_in_order(ground, percent);
    if spec_reads_over(ink, ground, percent, need) {
        assert forall|seen: Rgb| #[trigger]
            spec_within(seen, darkest, lightest) implies spec_contrasts(ink, seen, need) by {
            lemma_what_can_be_seen(ground, percent, seen);
        }
        if spec_luminance(ink) >= spec_luminance(darkest) {
            lemma_no_step_changes_sides(ink, darkest, lightest, need, 255);
        }
    }
    if spec_reads_between(ink, darkest, lightest, need) {
        assert forall|behind: Rgb, seen: Rgb| #[trigger]
            spec_seen(ground, percent, behind, seen) implies spec_contrasts(ink, seen, need) by {
            lemma_what_can_be_seen(ground, percent, seen);
            lemma_beside_the_two(ink, darkest, lightest, need, seen);
        }
    }
}

/// TW-4. An ink that reads whatever is behind has the contrast on every
/// colour between the darkest and the lightest, channel by channel. So the
/// answer holds for a system that rounds in some other way, as long as it
/// shows no channel outside the two.
pub proof fn lemma_tw4_anything_between_can_be_seen(
    ink: Rgb,
    ground: Rgb,
    percent: int,
    need: Contrast,
    seen: Rgb,
)
    requires
        0 <= percent <= 100,
        spec_reads_over(ink, ground, percent, need),
        percent * ground.red - 100 < 100 * seen.red < percent * ground.red + (100 - percent) * 255
            + 100,
        percent * ground.green - 100 < 100 * seen.green < percent * ground.green + (100 - percent)
            * 255 + 100,
        percent * ground.blue - 100 < 100 * seen.blue < percent * ground.blue + (100 - percent)
            * 255 + 100,
    ensures
        spec_contrasts(ink, seen, need),
{
    lemma_shares(ground.red, percent, 0);
    lemma_shares(ground.green, percent, 0);
    lemma_shares(ground.blue, percent, 0);
    lemma_what_can_be_seen(ground, percent, seen);
}

/// TW-4, in values. Without a cover nothing can be read, whatever the ink,
/// though `#767676` has 4.5:1 on black and on white. A solid ground is
/// itself.
pub proof fn lemma_tw4_a_middle_grey_is_hidden(ink: Rgb, ground: Rgb, need: Contrast)
    ensures
        ({
            let grey = |v: u8| Rgb { red: v, green: v, blue: v };
            &&& spec_contrasts(grey(0x76), grey(0), Contrast::FourAndAHalf)
            &&& spec_contrasts(grey(0x76), grey(255), Contrast::FourAndAHalf)
        }),
        !spec_reads_over(ink, ground, 0, need),
        spec_reads_over(ink, ground, 100, need) <==> spec_contrasts(ink, ground, need),
{
    lemma_hs7_linear_under_see_through_surfaces();
    lemma_greys_contrast(0x76, 0, Contrast::FourAndAHalf);
    lemma_greys_contrast(0x76, 255, Contrast::FourAndAHalf);
    lemma_solid_is_itself(ink, ground, need);
    assert(spec_seen(ground, 0, ink, ink));
    lemma_contrasts_are(ink, ink, need);
    lemma_hs7_luminance_lies_between_black_and_white(ink);
}

/// TW-4. A luminance with the twentieth that WCAG adds, by the channels.
spec fn spec_light(colour: Rgb) -> int {
    2126 * spec_linear(colour.red as int) + 7152 * spec_linear(colour.green as int) + 722
        * spec_linear(colour.blue as int) + 5_000_000
}

/// TW-4. Whether an ink reads at 4.5:1, by the channels of the two ends.
spec fn spec_reads_by_channels(ink: Rgb, ground: Rgb, percent: int) -> bool {
    2 * spec_light(ink) >= 9 * spec_light(spec_lightest(ground, percent)) || 2 * spec_light(
        spec_darkest(ground, percent),
    ) >= 9 * spec_light(ink)
}

/// TW-4. One ink under a cover at 4.5:1, by the channels of the two ends.
proof fn lemma_by_channels(ground: Rgb, ink: Rgb, percent: int)
    requires
        0 <= percent <= 100,
    ensures
        spec_all_read(ground, seq![ink], Contrast::FourAndAHalf, percent)
            <==> spec_reads_by_channels(ink, ground, percent),
{
    let darkest = spec_darkest(ground, percent);
    let lightest = spec_lightest(ground, percent);
    lemma_the_ends_are_in_order(ground, percent);
    lemma_hs7_luminance_rises(darkest, lightest);
    lemma_hs7_luminance_lies_between_black_and_white(ink);
    lemma_contrasts_are(ink, darkest, Contrast::FourAndAHalf);
    lemma_contrasts_are(ink, lightest, Contrast::FourAndAHalf);
    lemma_hs7_the_luminance_by_channels(ink);
    lemma_hs7_the_luminance_by_channels(darkest);
    lemma_hs7_the_luminance_by_channels(lightest);
    lemma_tw4_black_and_white_decide(ink, ground, percent, Contrast::FourAndAHalf);
    assert(seq![ink][0] == ink);
}

/// TW-5. One ink needs `found` percent at 4.5:1, by what is seen at that
/// percentage and at one less.
proof fn lemma_one_ink_needs(ground: Rgb, ink: Rgb, found: int)
    requires
        0 < found <= 100,
        found < 100 ==> spec_reads_by_channels(ink, ground, found),
        !spec_reads_by_channels(ink, ground, found - 1),
    ensures
        spec_cover(ground, seq![ink], Contrast::FourAndAHalf, 0) == found,
{
    lemma_by_channels(ground, ink, found);
    lemma_by_channels(ground, ink, found - 1);
    lemma_the_first_that_is_enough(ground, seq![ink], Contrast::FourAndAHalf, 0, found);
}

/// TW-5, in values: the examples on `#161a1c`.
proof fn lemma_covers_on_the_dark_ground()
    ensures
        ({
            let dark = Rgb { red: 0x16, green: 0x1a, blue: 0x1c };
            let on_dark = Rgb { red: 0xa8, green: 0xb3, blue: 0xb7 };
            let white = Rgb { red: 255, green: 255, blue: 255 };
            let text = Contrast::FourAndAHalf;
            &&& spec_cover(dark, seq![on_dark], text, 0) == 82
            &&& spec_cover(dark, seq![on_dark], text, 82) == 82
            &&& spec_cover(dark, seq![on_dark], text, 90) == 90
            &&& spec_cover(dark, seq![white, on_dark], text, 0) == 82
        }),
{
    let dark = Rgb { red: 0x16, green: 0x1a, blue: 0x1c };
    let on_dark = Rgb { red: 0xa8, green: 0xb3, blue: 0xb7 };
    let white = Rgb { red: 255, green: 255, blue: 255 };
    let text = Contrast::FourAndAHalf;
    lemma_hs7_linear_under_see_through_surfaces();
    lemma_one_ink_needs(dark, on_dark, 82);
    lemma_by_channels(dark, on_dark, 82);
    lemma_tw6_more_cover_never_hurts(dark, seq![on_dark], text, 82, 90);
    // White and the ink together: the ink decides.
    let both = seq![white, on_dark];
    lemma_by_channels(dark, on_dark, 81);
    lemma_by_channels(dark, white, 82);
    assert(seq![white][0] == white && seq![on_dark][0] == on_dark);
    lemma_the_first_that_is_enough(dark, both, text, 0, 82);
}

/// TW-5, in values, at 4.5:1. `#a8b3b7` on `#161a1c` needs 82 percent, and
/// `#4a5559` on `#f5f7f8` 81; white on black needs 54. White has 4.5:1 on
/// `#767676`, and on nothing lighter, so that ground has to be solid; and it
/// has not on `#777777`, which is answered as solid too. `#767676` on black
/// has 4.5:1 over black and over white with no cover at all and needs 99.
/// What is wanted counts where it is more.
pub proof fn lemma_tw5_covers_in_values()
    ensures
        ({
            let grey = |v: u8| Rgb { red: v, green: v, blue: v };
            let dark = Rgb { red: 0x16, green: 0x1a, blue: 0x1c };
            let on_dark = Rgb { red: 0xa8, green: 0xb3, blue: 0xb7 };
            let light = Rgb { red: 0xf5, green: 0xf7, blue: 0xf8 };
            let on_light = Rgb { red: 0x4a, green: 0x55, blue: 0x59 };
            let text = Contrast::FourAndAHalf;
            &&& spec_cover(dark, seq![on_dark], text, 0) == 82
            &&& spec_cover(dark, seq![on_dark], text, 82) == 82
            &&& spec_cover(dark, seq![on_dark], text, 90) == 90
            &&& spec_cover(light, seq![on_light], text, 0) == 81
            &&& spec_cover(grey(0), seq![grey(255)], text, 0) == 54
            &&& spec_cover(dark, seq![grey(255), on_dark], text, 0) == 82
            &&& spec_cover(grey(0x76), seq![grey(255)], text, 0) == 100
            &&& spec_contrasts(grey(255), grey(0x76), text)
            &&& spec_cover(grey(0x77), seq![grey(255)], text, 0) == 100
            &&& !spec_contrasts(grey(255), grey(0x77), text)
            &&& spec_cover(grey(0), seq![grey(0x76)], text, 0) == 99
        }),
{
    let grey = |v: u8| Rgb { red: v, green: v, blue: v };
    let dark = Rgb { red: 0x16, green: 0x1a, blue: 0x1c };
    let on_dark = Rgb { red: 0xa8, green: 0xb3, blue: 0xb7 };
    let light = Rgb { red: 0xf5, green: 0xf7, blue: 0xf8 };
    let on_light = Rgb { red: 0x4a, green: 0x55, blue: 0x59 };
    let text = Contrast::FourAndAHalf;
    lemma_hs7_linear_under_see_through_surfaces();
    lemma_covers_on_the_dark_ground();
    lemma_one_ink_needs(light, on_light, 81);
    lemma_one_ink_needs(grey(0), grey(255), 54);
    lemma_one_ink_needs(grey(0), grey(0x76), 99);
    lemma_one_ink_needs(grey(0x76), grey(255), 100);
    lemma_one_ink_needs(grey(0x77), grey(255), 100);
    lemma_hs7_the_luminance_by_channels(grey(255));
    lemma_hs7_the_luminance_by_channels(grey(0x76));
    lemma_hs7_the_luminance_by_channels(grey(0x77));
    lemma_contrasts_are(grey(255), grey(0x76), text);
    lemma_contrasts_are(grey(255), grey(0x77), text);
}

/// TW-6. A greater cover never hides what can be read under a lower one.
pub proof fn lemma_tw6_more_cover_never_hurts(
    ground: Rgb,
    inks: Seq<Rgb>,
    need: Contrast,
    percent: int,
    more: int,
)
    requires
        0 <= percent <= more <= 100,
        spec_all_read(ground, inks, need, percent),
    ensures
        spec_all_read(ground, inks, need, more),
{
    assert forall|i: int| 0 <= i < inks.len() implies spec_reads_over(
        #[trigger] inks[i],
        ground,
        more,
        need,
    ) by {
        assert forall|behind: Rgb, seen: Rgb| #[trigger]
            spec_seen(ground, more, behind, seen) implies spec_contrasts(inks[i], seen, need) by {
            lemma_what_can_be_seen(ground, more, seen);
            lemma_more_cover_shows_less(ground.red, percent, more);
            lemma_more_cover_shows_less(ground.green, percent, more);
            lemma_more_cover_shows_less(ground.blue, percent, more);
            lemma_what_can_be_seen(ground, percent, seen);
        }
    }
}

/// TW-7, in values, at 4.5:1. `#767676` on black stays as it is where the
/// black is solid, becomes `#9b9b9b` where it covers 80 percent and
/// `#fefefe` at 54, and nothing can be read at 53. `#888888` on white
/// becomes `#767676` where the white is solid, and `#565656` at 80. On black
/// and on white at 80 percent together nothing can be read.
pub proof fn lemma_tw7_colours_in_values()
    ensures
        ({
            let grey = |v: u8| Rgb { red: v, green: v, blue: v };
            let black = |cover: u8| Ground { colour: grey(0), cover };
            let white = |cover: u8| Ground { colour: grey(255), cover };
            let text = Contrast::FourAndAHalf;
            &&& spec_readable_through(grey(0x76), seq![black(100)], text) == Some(grey(0x76))
            &&& spec_readable_through(grey(0x76), seq![black(255)], text) == Some(grey(0x76))
            &&& spec_readable_through(grey(0x76), seq![black(80)], text) == Some(grey(0x9b))
            &&& spec_readable_through(grey(0x76), seq![black(54)], text) == Some(grey(0xfe))
            &&& spec_readable_through(grey(0x76), seq![black(53)], text) is None
            &&& spec_readable_through(grey(0x88), seq![white(100)], text) == Some(grey(0x76))
            &&& spec_readable_through(grey(0x88), seq![white(80)], text) == Some(grey(0x56))
            &&& spec_readable_through(grey(0x88), seq![black(80), white(80)], text) is None
        }),
{
    let grey = |v: u8| Rgb { red: v, green: v, blue: v };
    let black = |cover: u8| Ground { colour: grey(0), cover };
    let white = |cover: u8| Ground { colour: grey(255), cover };
    let text = Contrast::FourAndAHalf;
    lemma_hs7_linear_under_see_through_surfaces();
    // Solid grounds.
    lemma_no_step_is_the_colour(grey(0x76));
    lemma_greys_contrast(0x76, 0, text);
    lemma_solid_is_itself(grey(0x76), grey(0), text);
    lemma_tk8_greys_in_values();
    lemma_solid_grounds(grey(0x88), seq![white(100)], text, 0);
    lemma_tk8_a_step_of_the_search(grey(0x88), seq![grey(255)], text, 0);
    assert(spec_colours(seq![white(100)]) =~= seq![grey(255)]);
    // Black at 80 percent can be seen up to `#333333`: 68 steps give
    // `#9b9b9b`.
    lemma_greys_contrast(0, 0x33, text);
    lemma_greys_contrast(0x9a, 0x33, text);
    lemma_greys_contrast(0x9b, 0x33, text);
    lemma_greys_contrast(0x9b, 0, text);
    lemma_greys_hidden(seq![black(80)], 0, text, 0x33, 0, 0x9a);
    lemma_tk6_a_grey_stays_a_grey(0x76, Pole::White, 67);
    lemma_tk6_a_grey_stays_a_grey(0x76, Pole::Black, 67);
    lemma_greys_passed(0x76, seq![black(80)], text, 0, 0x9a, 68);
    lemma_tk6_a_grey_stays_a_grey(0x76, Pole::White, 68);
    lemma_a_grey_reads(0x9b, black(80), text, 0, 0x33);
    // At 54 percent up to `#767676`: 253 steps give `#fefefe`.
    lemma_greys_contrast(0, 0, text);
    lemma_greys_contrast(0x74, 0, text);
    lemma_greys_contrast(0x75, 0x76, text);
    lemma_greys_contrast(0xfd, 0x76, text);
    lemma_greys_contrast(0xfe, 0x76, text);
    lemma_greys_contrast(0xfe, 0, text);
    lemma_greys_hidden(seq![black(54)], 0, text, 0, 0, 0x74);
    lemma_greys_hidden(seq![black(54)], 0, text, 0x76, 0x75, 0xfd);
    lemma_tk6_a_grey_stays_a_grey(0x76, Pole::White, 252);
    lemma_tk6_a_grey_stays_a_grey(0x76, Pole::Black, 252);
    lemma_greys_passed(0x76, seq![black(54)], text, 0, 0xfd, 253);
    lemma_tk6_a_grey_stays_a_grey(0x76, Pole::White, 253);
    lemma_a_grey_reads(0xfe, black(54), text, 0, 0x76);
    // At 53 percent up to `#787878`, which hides white too.
    lemma_greys_contrast(0x75, 0x78, text);
    lemma_greys_contrast(255, 0x78, text);
    lemma_greys_hidden(seq![black(53)], 0, text, 0, 0, 0x74);
    lemma_greys_hidden(seq![black(53)], 0, text, 0x78, 0x75, 255);
    lemma_tk6_a_grey_stays_a_grey(0x76, Pole::White, 255);
    lemma_tk6_a_grey_stays_a_grey(0x76, Pole::Black, 255);
    lemma_greys_passed(0x76, seq![black(53)], text, 0, 255, 256);
    // White at 80 percent can be seen down to `#cccccc`: 93 steps give
    // `#565656`.
    lemma_greys_contrast(0x57, 0xcc, text);
    lemma_greys_contrast(255, 0xcc, text);
    lemma_greys_contrast(0x56, 0xcc, text);
    lemma_greys_contrast(0x56, 255, text);
    lemma_greys_hidden(seq![white(80)], 0, text, 0xcc, 0x57, 255);
    lemma_tk6_a_grey_stays_a_grey(0x88, Pole::White, 92);
    lemma_tk6_a_grey_stays_a_grey(0x88, Pole::Black, 92);
    lemma_greys_passed(0x88, seq![white(80)], text, 0x57, 255, 93);
    lemma_tk6_a_grey_stays_a_grey(0x88, Pole::White, 93);
    lemma_tk6_a_grey_stays_a_grey(0x88, Pole::Black, 93);
    assert(spec_hidden(spec_mix_channel(0x88, Pole::White, 93), seq![white(80)], text));
    lemma_a_grey_reads(0x56, white(80), text, 0xcc, 255);
    // Every grey is hidden on the one or on the other.
    let both = seq![black(80), white(80)];
    lemma_greys_hidden(both, 0, text, 0x33, 0, 0x9a);
    lemma_greys_hidden(both, 1, text, 0xcc, 0x57, 255);
    lemma_tk6_a_grey_stays_a_grey(0x88, Pole::White, 255);
    lemma_tk6_a_grey_stays_a_grey(0x88, Pole::Black, 255);
    lemma_greys_passed(0x88, both, text, 0, 255, 256);
}

/// TW-7 with TW-5, and Q1172. A mark that is among the inks a cover was
/// found for, each of which can be read on the ground itself, needs no
/// change at that cover or at a greater one.
pub proof fn lemma_tw7_a_mark_among_the_inks_stays(
    ground: Rgb,
    inks: Seq<Rgb>,
    need: Contrast,
    wanted: int,
    mark: int,
    cover: u8,
)
    requires
        0 <= wanted,
        0 <= mark < inks.len(),
        forall|i: int| 0 <= i < inks.len() ==> spec_contrasts(#[trigger] inks[i], ground, need),
        spec_cover(ground, inks, need, wanted) <= cover,
    ensures
        spec_readable_through(inks[mark], seq![Ground { colour: ground, cover }], need) == Some(
            inks[mark],
        ),
{
    let grounds = seq![Ground { colour: ground, cover }];
    let percent = spec_percent(grounds[0]);
    let found = spec_cover(ground, inks, need, wanted);
    lemma_what_a_cover_does(ground, inks, need, wanted);
    lemma_cover_from(ground, inks, need, wanted);
    lemma_tw6_more_cover_never_hurts(ground, inks, need, found, percent);
    lemma_no_step_is_the_colour(inks[mark]);
}

} // verus!
