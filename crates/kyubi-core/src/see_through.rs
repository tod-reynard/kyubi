// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! See-through surfaces: what a window is drawn with, how much of a colour
//! has to lie over something Kyubi does not control so that what is written
//! on it can be read, and the nearest colour that can be read there.
//!
//! Component 171 of [verification.md](../../../docs/verification.md),
//! properties TW-1 to TW-11, from D884, D883, D885 and D1004 and the plan
//! ([runtime-theming.md](../../../docs/plans/runtime-theming.md)).
//! The shell asks [`window_effect`] what to draw a window with, [`cover`]
//! how opaque a see-through surface has to be, and [`readable_through`] for
//! a colour that is not among the ones `cover` was asked for, such as the
//! system's accent colour.
//!
//! What lies behind may be any colour ([`ANYTHING`]), as the desktop is, or
//! one of the shades of a picture ([`Behind`]). The contrast and the mix are
//! those of [`crate::theme_lookup`] (TV-6 and TV-7), in integers.
use crate::rich_text::{Rgb, luminance};
#[cfg(verus_only)]
use crate::rich_text::{
    lemma_hs7_linear_over_a_picture, lemma_hs7_linear_under_see_through_surfaces,
    lemma_hs7_luminance_lies_between_black_and_white, lemma_hs7_luminance_rises,
    lemma_hs7_the_luminance_by_channels, lemma_hs7_the_next_colour_is_near,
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

/// The shades that can lie behind a ground: in each channel every value
/// between that of `darkest` and that of `lightest`, both of them too. For a
/// picture they are the least and the greatest value that any of its pixels
/// has in that channel, so neither has to be a colour of the picture.
///
/// A channel in which `darkest` is above `lightest` says nothing, and counts
/// as one that can have any value (TW-9).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Behind {
    /// The least value in each channel.
    pub darkest: Rgb,
    /// The greatest value in each channel.
    pub lightest: Rgb,
}

/// Any colour at all, as with the desktop behind a window (TW-9).
pub const ANYTHING: Behind = Behind {
    darkest: Rgb { red: 0, green: 0, blue: 0 },
    lightest: Rgb { red: 255, green: 255, blue: 255 },
};

/// A colour laid over something that Kyubi does not control.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Ground {
    /// The colour.
    pub colour: Rgb,
    /// How opaque it is, in percent. More than 100 counts as 100.
    pub cover: u8,
    /// The shades that can lie behind it.
    pub behind: Behind,
}

/// TW-1. What a window is drawn with: solid where that is wanted or anything
/// forbids another, as a picture behind everything in the window does, and
/// otherwise the nearest effect that the system can draw. A wallpaper may
/// become a blur, and neither a blur nor glass a wallpaper.
pub closed spec fn spec_drawn(
    wanted: Effect,
    high_contrast: bool,
    picture: bool,
    transparency: Transparency,
    can: Can,
) -> Drawn {
    if high_contrast || picture || transparency is Off {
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

/// TW-9. Whether a channel behind a ground can have a value: any value from
/// the least to the greatest, and any at all where those two are crossed.
pub open spec fn spec_channel_behind(darkest: u8, lightest: u8, value: u8) -> bool {
    darkest <= lightest ==> darkest <= value <= lightest
}

/// TW-9. Whether a colour is among the shades that can lie behind.
pub open spec fn spec_can_be_behind(behind: Behind, shade: Rgb) -> bool {
    &&& spec_channel_behind(behind.darkest.red, behind.lightest.red, shade.red)
    &&& spec_channel_behind(behind.darkest.green, behind.lightest.green, shade.green)
    &&& spec_channel_behind(behind.darkest.blue, behind.lightest.blue, shade.blue)
}

/// TW-9. The darkest shade that can lie behind: black in a channel that
/// says nothing.
pub closed spec fn spec_darkest_behind(behind: Behind) -> Rgb {
    let channel = |darkest: u8, lightest: u8|
        if darkest <= lightest {
            darkest
        } else {
            0
        };
    Rgb {
        red: channel(behind.darkest.red, behind.lightest.red),
        green: channel(behind.darkest.green, behind.lightest.green),
        blue: channel(behind.darkest.blue, behind.lightest.blue),
    }
}

/// TW-9. The lightest shade that can lie behind: white in a channel that
/// says nothing.
pub closed spec fn spec_lightest_behind(behind: Behind) -> Rgb {
    let channel = |darkest: u8, lightest: u8|
        if darkest <= lightest {
            lightest
        } else {
            255
        };
    Rgb {
        red: channel(behind.darkest.red, behind.lightest.red),
        green: channel(behind.darkest.green, behind.lightest.green),
        blue: channel(behind.darkest.blue, behind.lightest.blue),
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

/// TW-4. Whether an ink reads where `percent` of `ground` lie over what is
/// behind: it has the contrast on every colour that can be seen there,
/// whichever of the shades is behind.
pub closed spec fn spec_reads_over(
    ink: Rgb,
    ground: Rgb,
    percent: int,
    need: Contrast,
    behind: Behind,
) -> bool {
    forall|shade: Rgb, seen: Rgb|
        spec_can_be_behind(behind, shade) && #[trigger] spec_seen(ground, percent, shade, seen)
            ==> spec_contrasts(ink, seen, need)
}

/// TW-4. The darkest colour that can be seen: over the darkest shade,
/// rounded down.
pub closed spec fn spec_darkest(ground: Rgb, percent: int, behind: Behind) -> Rgb {
    let least = spec_darkest_behind(behind);
    let channel = |c: u8, under: u8| ((percent * c + (100 - percent) * under) / 100) as u8;
    Rgb {
        red: channel(ground.red, least.red),
        green: channel(ground.green, least.green),
        blue: channel(ground.blue, least.blue),
    }
}

/// TW-4. The lightest colour that can be seen: over the lightest shade,
/// rounded up.
pub closed spec fn spec_lightest(ground: Rgb, percent: int, behind: Behind) -> Rgb {
    let greatest = spec_lightest_behind(behind);
    let channel = |c: u8, under: u8| ((percent * c + (100 - percent) * under + 99) / 100) as u8;
    Rgb {
        red: channel(ground.red, greatest.red),
        green: channel(ground.green, greatest.green),
        blue: channel(ground.blue, greatest.blue),
    }
}

/// TW-5. Whether every ink reads where `percent` of `ground` lie over what
/// is behind.
pub closed spec fn spec_all_read(
    ground: Rgb,
    inks: Seq<Rgb>,
    need: Contrast,
    percent: int,
    behind: Behind,
) -> bool {
    forall|i: int|
        0 <= i < inks.len() ==> spec_reads_over(#[trigger] inks[i], ground, percent, need, behind)
}

/// TW-5. The least cover from `percent` on under which every ink reads, and
/// 100 where there is none.
pub closed spec fn spec_cover_from(
    ground: Rgb,
    inks: Seq<Rgb>,
    need: Contrast,
    percent: int,
    behind: Behind,
) -> int
    decreases 100 - percent,
{
    if percent >= 100 {
        100
    } else if spec_all_read(ground, inks, need, percent, behind) {
        percent
    } else {
        spec_cover_from(ground, inks, need, percent + 1, behind)
    }
}

/// TW-5. The cover for a surface that is wanted at `wanted` percent.
pub closed spec fn spec_cover(
    ground: Rgb,
    inks: Seq<Rgb>,
    need: Contrast,
    wanted: int,
    behind: Behind,
) -> int {
    spec_cover_from(ground, inks, need, wanted, behind)
}

/// TW-5, a second time: whether some ink cannot be read under this cover:
/// there is a shade behind and a rounding that hide it.
pub open spec fn spec_hides(
    ground: Rgb,
    inks: Seq<Rgb>,
    need: Contrast,
    percent: int,
    behind: Behind,
) -> bool {
    exists|i: int, shade: Rgb, seen: Rgb|
        0 <= i < inks.len() && spec_can_be_behind(behind, shade) && #[trigger] spec_shows(
            ground,
            percent,
            shade,
            seen,
        ) && !spec_contrasts(#[trigger] inks[i], seen, need)
}

/// TW-7. The cover of a ground, at most 100 percent.
pub open spec fn spec_percent(ground: Ground) -> int {
    if ground.cover <= 100 {
        ground.cover as int
    } else {
        100
    }
}

/// TW-7. Whether an ink reads on every ground, whichever of its shades is
/// behind each.
pub closed spec fn spec_reads_through(ink: Rgb, grounds: Seq<Ground>, need: Contrast) -> bool {
    forall|i: int|
        0 <= i < grounds.len() ==> spec_reads_over(
            ink,
            (#[trigger] grounds[i]).colour,
            spec_percent(grounds[i]),
            need,
            grounds[i].behind,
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

/// The darkest shade that can lie behind (TW-9).
fn darkest_behind(behind: Behind) -> (r: Rgb)
    ensures
        r == spec_darkest_behind(behind),
{
    Rgb {
        red: if behind.darkest.red <= behind.lightest.red {
            behind.darkest.red
        } else {
            0
        },
        green: if behind.darkest.green <= behind.lightest.green {
            behind.darkest.green
        } else {
            0
        },
        blue: if behind.darkest.blue <= behind.lightest.blue {
            behind.darkest.blue
        } else {
            0
        },
    }
}

/// The lightest shade that can lie behind (TW-9).
fn lightest_behind(behind: Behind) -> (r: Rgb)
    ensures
        r == spec_lightest_behind(behind),
{
    Rgb {
        red: if behind.darkest.red <= behind.lightest.red {
            behind.lightest.red
        } else {
            255
        },
        green: if behind.darkest.green <= behind.lightest.green {
            behind.lightest.green
        } else {
            255
        },
        blue: if behind.darkest.blue <= behind.lightest.blue {
            behind.lightest.blue
        } else {
            255
        },
    }
}

/// A hundred times the mix of a channel with what is under it (TW-3).
fn hundredfold(ground: u8, percent: u8, under: u8) -> (r: u32)
    requires
        percent <= 100,
    ensures
        r == percent * ground + (100 - percent) * under,
        r <= 25_500,
{
    proof {
        lemma_shares(ground, percent as int, under);
    }
    u32::from(percent) * u32::from(ground) + u32::from(100 - percent) * u32::from(under)
}

/// The darkest colour that can be seen (TW-4).
#[expect(
    clippy::cast_possible_truncation,
    reason = "at most a hundred hundredths of a value up to 255 are at most 255 (TW-4)"
)]
fn darkest(ground: Rgb, percent: u8, behind: Behind) -> (r: Rgb)
    requires
        percent <= 100,
    ensures
        r == spec_darkest(ground, percent as int, behind),
{
    let least = darkest_behind(behind);
    Rgb {
        red: (hundredfold(ground.red, percent, least.red) / 100) as u8,
        green: (hundredfold(ground.green, percent, least.green) / 100) as u8,
        blue: (hundredfold(ground.blue, percent, least.blue) / 100) as u8,
    }
}

/// The lightest colour that can be seen (TW-4).
#[expect(
    clippy::cast_possible_truncation,
    reason = "a mix of two values up to 255 is at most 255, rounded up as well (TW-4)"
)]
fn lightest(ground: Rgb, percent: u8, behind: Behind) -> (r: Rgb)
    requires
        percent <= 100,
    ensures
        r == spec_lightest(ground, percent as int, behind),
{
    let greatest = lightest_behind(behind);
    // With 99 hundredths more, rounding down rounds the mix up.
    let red = hundredfold(ground.red, percent, greatest.red) + 99;
    let green = hundredfold(ground.green, percent, greatest.green) + 99;
    let blue = hundredfold(ground.blue, percent, greatest.blue) + 99;
    Rgb { red: (red / 100) as u8, green: (green / 100) as u8, blue: (blue / 100) as u8 }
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
fn all_read(ground: Rgb, inks: &[Rgb], need: Contrast, percent: u8, behind: Behind) -> (r: bool)
    requires
        percent <= 100,
    ensures
        r == spec_all_read(ground, inks@, need, percent as int, behind),
{
    let dark = darkest(ground, percent, behind);
    let light = lightest(ground, percent, behind);
    let mut at = 0;
    while at < inks.len()
        invariant
            at <= inks@.len(),
            percent <= 100,
            dark == spec_darkest(ground, percent as int, behind),
            light == spec_lightest(ground, percent as int, behind),
            forall|i: int|
                0 <= i < at ==> spec_reads_over(
                    #[trigger] inks@[i],
                    ground,
                    percent as int,
                    need,
                    behind,
                ),
        decreases inks@.len() - at,
    {
        proof {
            lemma_tw4_the_two_ends_decide(inks@[at as int], ground, percent as int, need, behind);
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
                    grounds@[i].behind,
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
            lemma_tw4_the_two_ends_decide(ink, ground.colour, percent as int, need, ground.behind);
        }
        if !reads_between(
            ink,
            darkest(ground.colour, percent, ground.behind),
            lightest(ground.colour, percent, ground.behind),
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
/// high contrast, `picture` whether a picture is drawn behind everything in
/// the window, `transparency` what the operating system says of its own
/// setting, and `can` what its windows can be drawn with.
///
/// A picture is drawn only once its shades are known. One that is still
/// being decoded, or could not be, is no `picture` here (D1004).
///
/// - TW-1: solid where solid is wanted, in high contrast, with a picture,
///   which hides what is behind the window, and where the system's
///   transparency is off. Otherwise a wallpaper where the system has it,
///   else a blur where it has that, else solid; and for a blur or glass a
///   blur where it has that, else solid.
/// - TW-2: so what is drawn is always something the system can draw, and a
///   setting that is unknown forbids nothing.
/// - TW-8: the function has no precondition and never panics.
pub fn window_effect(
    wanted: Effect,
    high_contrast: bool,
    picture: bool,
    transparency: Transparency,
    can: Can,
) -> (r: Drawn)
    ensures
        r == spec_drawn(wanted, high_contrast, picture, transparency, can),
        // TW-1 and TW-2, a second time, by what is drawn.
        r is Wallpaper <==> wanted is Wallpaper && !high_contrast && !picture && !(
        transparency is Off) && can.wallpaper,
        r is Blur <==> !high_contrast && !picture && !(transparency is Off) && can.blur && (
        wanted is Blur || wanted is Glass || (wanted is Wallpaper && !can.wallpaper)),
        // TW-2. What forbids it.
        wanted is Solid ==> r is Solid,
        high_contrast ==> r is Solid,
        picture ==> r is Solid,
        transparency is Off ==> r is Solid,
        // TW-2. Only what the system can draw.
        !can.wallpaper && !can.blur ==> r is Solid,
{
    if high_contrast || picture || matches!(transparency, Transparency::Off) {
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
/// have, `wanted` how opaque the theme or the user wants it, and `behind`
/// the shades that can lie under it: those of the picture, or [`ANYTHING`].
///
/// - TW-3: where `p` percent of the ground lie over a colour, each channel
///   is seen as `(p * ground + (100 - p) * behind) / 100`, rounded down or
///   up.
/// - TW-4: an ink is readable at a cover when it has the contrast on every
///   colour that can be seen there, whichever of the shades is behind. It is
///   not enough that it has it over the darkest and over the lightest: an
///   ink between the two in luminance is hidden by a colour like its own.
/// - TW-5: the answer is the least cover, from `wanted` up, at which every
///   ink is readable, and 100 where there is none. Where every ink can be
///   read on the ground itself, every ink can be read at the answer. Where
///   one cannot, and the ground is among the shades, as it is among all
///   colours, the answer is 100. Without an ink it is `wanted`. A `wanted`
///   of more than 100 counts as 100.
/// - TW-6: where the ground is among the shades, the inks are readable at
///   every greater cover as well. Where it is not they need not be: ask
///   again with the greater cover as `wanted`.
/// - TW-9: the shades are every colour between the darkest and the lightest
///   in each channel, and a channel in which those are crossed can have any
///   value.
/// - TW-10: fewer shades never need more cover, and what has the ground's
///   own colour needs none.
/// - TW-8: the function has no precondition and never panics.
pub fn cover(ground: Rgb, inks: &[Rgb], need: Contrast, wanted: u8, behind: Behind) -> (r: u8)
    ensures
        r as int == spec_cover(ground, inks@, need, wanted as int, behind),
        // TW-5. Never less opaque than wanted, and never more than 100.
        r <= 100,
        wanted <= 100 ==> wanted <= r,
        wanted > 100 ==> r == 100,
        // TW-4 and TW-5, a second time, in numbers: whichever shade is
        // behind and however it is rounded, every ink has the contrast on
        // what is seen.
        r < 100 || (forall|i: int|
            0 <= i < inks@.len() ==> spec_contrasts(#[trigger] inks@[i], ground, need)) ==> forall|
            i: int,
            shade: Rgb,
            seen: Rgb,
        |
            0 <= i < inks@.len() && spec_can_be_behind(behind, shade) && #[trigger] spec_shows(
                ground,
                r as int,
                shade,
                seen,
            ) ==> spec_contrasts(#[trigger] inks@[i], seen, need),
        // TW-5, a second time: a lower cover would leave an ink that some
        // shade behind can hide.
        forall|less: int|
            wanted <= less < r ==> #[trigger] spec_hides(ground, inks@, need, less, behind),
        // TW-5. An ink that cannot be read on the ground itself, where the
        // ground's own colour can be behind it too.
        spec_can_be_behind(behind, ground) && (exists|i: int|
            0 <= i < inks@.len() && !spec_contrasts(#[trigger] inks@[i], ground, need)) ==> r
            == 100,
        // TW-5. No ink.
        inks@.len() == 0 && wanted <= 100 ==> r == wanted,
        // TW-10. Nothing behind but the ground's own colour.
        behind.darkest == ground && behind.lightest == ground && wanted <= 100 && (forall|i: int|
            0 <= i < inks@.len() ==> spec_contrasts(#[trigger] inks@[i], ground, need)) ==> r
            == wanted,
{
    let mut percent = wanted;
    proof {
        lemma_cover_from(ground, inks@, need, wanted as int, behind);
        lemma_what_a_cover_does(ground, inks@, need, wanted as int, behind);
    }
    while percent < 100 && !all_read(ground, inks, need, percent, behind)
        invariant
            wanted <= 100 ==> percent <= 100,
            wanted > 100 ==> percent == wanted,
            spec_cover_from(ground, inks@, need, wanted as int, behind) == spec_cover_from(
                ground,
                inks@,
                need,
                percent as int,
                behind,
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
/// whichever of the ground's shades is behind, and otherwise the mix with
/// white or with black that can after the fewest steps of 1/255.
///
/// - TW-7: this is [`crate::theme_lookup::readable`] (TV-8), asked of every
///   colour that can be seen on each ground at its cover (TW-3, TW-4). A
///   colour that can be read is not changed; with as many steps either way
///   it is white that is mixed in; and the answer is `None` exactly when no
///   mix can be read. Grounds that are all solid give the answer of
///   `readable` for their colours. Without a ground the colour is not
///   changed. A cover of more than 100 counts as 100.
/// - TW-11: on grounds with fewer shades behind them no colour is lost that
///   could be read with more.
/// - TW-8: the function has no precondition and never panics.
pub fn readable_through(colour: Rgb, grounds: &[Ground], need: Contrast) -> (r: Option<Rgb>)
    ensures
        r == spec_readable_through(colour, grounds@, need),
        // TW-7, a second time, in numbers: whichever shade is behind and
        // however it is rounded, what is answered has the contrast on what
        // is seen.
        r matches Some(found) ==> forall|i: int, shade: Rgb, seen: Rgb|
            0 <= i < grounds@.len() && spec_can_be_behind((#[trigger] grounds@[i]).behind, shade)
                && #[trigger] spec_shows(grounds@[i].colour, spec_percent(grounds@[i]), shade, seen)
                ==> spec_contrasts(found, seen, need),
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

/// TW-4. A channel is mixed no darker over a value than over a lower one, and
/// no lighter than over a higher one.
proof fn lemma_between_the_ends(ground: u8, percent: int, least: u8, under: u8, greatest: u8)
    requires
        0 <= percent <= 100,
        least <= under <= greatest,
    ensures
        0 <= percent * ground + (100 - percent) * least <= percent * ground + (100 - percent)
            * under <= percent * ground + (100 - percent) * greatest <= 25_500,
{
    lemma_shares(ground, percent, least);
    lemma_shares(ground, percent, greatest);
    assert((100 - percent) * least <= (100 - percent) * under <= (100 - percent) * greatest)
        by (nonlinear_arith)
        requires
            0 <= percent <= 100,
            least <= under <= greatest,
    ;
}

/// TW-10. A channel over its own value is seen as itself, whatever the cover.
proof fn lemma_over_its_own_value(value: u8, percent: int, seen: u8)
    ensures
        spec_seen_channel(value, percent, value, seen) <==> seen == value,
{
    assert(percent * value + (100 - percent) * value == 100 * value) by (nonlinear_arith);
}

/// TW-4. A channel can be seen as every value between its darkest and its
/// lightest, and `under` is what to lay it over: a value from the least to
/// the greatest that can be behind.
proof fn lemma_channel_reached(
    ground: u8,
    percent: int,
    seen: u8,
    least: u8,
    greatest: u8,
) -> (under: u8)
    requires
        0 <= percent <= 100,
        least <= greatest,
        (percent * ground + (100 - percent) * least) / 100 <= seen <= (percent * ground + (100
            - percent) * greatest + 99) / 100,
    ensures
        least <= under <= greatest,
        spec_seen_channel(ground, percent, under, seen),
{
    let share = percent * ground;
    let rest = 100 - percent;
    lemma_between_the_ends(ground, percent, least, greatest, greatest);
    if 100 * seen <= share + rest * least {
        least
    } else if share + rest * greatest <= 100 * seen {
        greatest
    } else {
        let short = 100 * seen - share;
        assert(rest > 0) by (nonlinear_arith)
            requires
                0 <= rest,
                rest * least < short < rest * greatest,
        ;
        let under = (short + rest - 1) / rest;
        assert(short <= rest * under < short + rest && least <= under <= greatest)
            by (nonlinear_arith)
            requires
                rest > 0,
                rest * least < short < rest * greatest,
                under == (short + rest - 1) / rest,
        ;
        under as u8
    }
}

/// TW-4. The colours that can be seen are those between the darkest and the
/// lightest in every channel.
proof fn lemma_what_can_be_seen(ground: Rgb, percent: int, seen: Rgb, behind: Behind)
    requires
        0 <= percent <= 100,
    ensures
        spec_within(
            seen,
            spec_darkest(ground, percent, behind),
            spec_lightest(ground, percent, behind),
        ) <==> exists|shade: Rgb|
            spec_can_be_behind(behind, shade) && #[trigger] spec_seen(ground, percent, shade, seen),
{
    let darkest = spec_darkest(ground, percent, behind);
    let lightest = spec_lightest(ground, percent, behind);
    let least = spec_darkest_behind(behind);
    let greatest = spec_lightest_behind(behind);
    lemma_between_the_ends(ground.red, percent, least.red, least.red, greatest.red);
    lemma_between_the_ends(ground.green, percent, least.green, least.green, greatest.green);
    lemma_between_the_ends(ground.blue, percent, least.blue, least.blue, greatest.blue);
    if spec_within(seen, darkest, lightest) {
        let red = lemma_channel_reached(ground.red, percent, seen.red, least.red, greatest.red);
        let green = lemma_channel_reached(
            ground.green,
            percent,
            seen.green,
            least.green,
            greatest.green,
        );
        let blue = lemma_channel_reached(
            ground.blue,
            percent,
            seen.blue,
            least.blue,
            greatest.blue,
        );
        assert(spec_seen(ground, percent, Rgb { red, green, blue }, seen));
    }
    if exists|shade: Rgb|
        spec_can_be_behind(behind, shade) && #[trigger] spec_seen(ground, percent, shade, seen) {
        let shade = choose|shade: Rgb|
            spec_can_be_behind(behind, shade) && #[trigger] spec_seen(ground, percent, shade, seen);
        lemma_between_the_ends(ground.red, percent, least.red, shade.red, greatest.red);
        lemma_between_the_ends(ground.green, percent, least.green, shade.green, greatest.green);
        lemma_between_the_ends(ground.blue, percent, least.blue, shade.blue, greatest.blue);
    }
}

/// TW-4. The darkest colour is no lighter than the lightest in any channel.
proof fn lemma_the_ends_are_in_order(ground: Rgb, percent: int, behind: Behind)
    requires
        0 <= percent <= 100,
    ensures
        ({
            let darkest = spec_darkest(ground, percent, behind);
            let lightest = spec_lightest(ground, percent, behind);
            spec_within(darkest, darkest, lightest) && spec_within(lightest, darkest, lightest)
        }),
{
    let least = spec_darkest_behind(behind);
    let greatest = spec_lightest_behind(behind);
    lemma_between_the_ends(ground.red, percent, least.red, least.red, greatest.red);
    lemma_between_the_ends(ground.green, percent, least.green, least.green, greatest.green);
    lemma_between_the_ends(ground.blue, percent, least.blue, least.blue, greatest.blue);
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
/// lightest value, where the ground lies between the two that are behind.
proof fn lemma_more_cover_shows_less(ground: u8, percent: int, more: int, least: u8, greatest: u8)
    requires
        0 <= percent <= more <= 100,
        least <= ground <= greatest,
    ensures
        0 <= percent * ground + (100 - percent) * least <= more * ground + (100 - more) * least,
        more * ground + (100 - more) * greatest <= percent * ground + (100 - percent) * greatest
            <= 25_500,
{
    lemma_between_the_ends(ground, percent, least, least, greatest);
    assert(percent * ground + (100 - percent) * least <= more * ground + (100 - more) * least)
        by (nonlinear_arith)
        requires
            percent <= more,
            least <= ground,
    ;
    assert(more * ground + (100 - more) * greatest <= percent * ground + (100 - percent) * greatest)
        by (nonlinear_arith)
        requires
            percent <= more,
            ground <= greatest,
    ;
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
proof fn lemma_solid_is_itself(ink: Rgb, ground: Rgb, need: Contrast, behind: Behind)
    ensures
        spec_reads_over(ink, ground, 100, need, behind) <==> spec_contrasts(ink, ground, need),
{
    assert(spec_can_be_behind(behind, spec_darkest_behind(behind)));
    assert(spec_seen(ground, 100, spec_darkest_behind(behind), ground));
}

/// TW-5. The search for a cover ends on the least one from `percent` on
/// under which every ink reads, or on 100.
proof fn lemma_cover_from(ground: Rgb, inks: Seq<Rgb>, need: Contrast, percent: int, behind: Behind)
    ensures
        ({
            let found = spec_cover_from(ground, inks, need, percent, behind);
            &&& found <= 100
            &&& percent <= 100 ==> percent <= found
            &&& percent > 100 ==> found == 100
            &&& found < 100 ==> spec_all_read(ground, inks, need, found, behind)
            &&& forall|less: int|
                percent <= less < found ==> !#[trigger] spec_all_read(
                    ground,
                    inks,
                    need,
                    less,
                    behind,
                )
        }),
    decreases 100 - percent,
{
    if percent < 100 && !spec_all_read(ground, inks, need, percent, behind) {
        lemma_cover_from(ground, inks, need, percent + 1, behind);
    }
}

/// TW-5. What the cover found does, in the words of `cover`'s contract.
proof fn lemma_what_a_cover_does(
    ground: Rgb,
    inks: Seq<Rgb>,
    need: Contrast,
    wanted: int,
    behind: Behind,
)
    requires
        0 <= wanted,
    ensures
        ({
            let found = spec_cover_from(ground, inks, need, wanted, behind);
            &&& found < 100 || (forall|i: int|
                0 <= i < inks.len() ==> spec_contrasts(#[trigger] inks[i], ground, need))
                ==> spec_all_read(ground, inks, need, found, behind)
            &&& found < 100 && spec_can_be_behind(behind, ground) ==> forall|i: int|
                0 <= i < inks.len() ==> spec_contrasts(#[trigger] inks[i], ground, need)
            &&& forall|less: int|
                wanted <= less < found ==> #[trigger] spec_hides(ground, inks, need, less, behind)
            &&& forall|i: int, shade: Rgb, seen: Rgb|
                spec_all_read(ground, inks, need, found, behind) && 0 <= i < inks.len()
                    && spec_can_be_behind(behind, shade) && #[trigger] spec_shows(
                    ground,
                    found,
                    shade,
                    seen,
                ) ==> spec_contrasts(#[trigger] inks[i], seen, need)
            &&& inks.len() == 0 && wanted <= 100 ==> found == wanted
            &&& behind.darkest == ground && behind.lightest == ground && wanted <= 100 && (forall|
                i: int,
            |
                0 <= i < inks.len() ==> spec_contrasts(#[trigger] inks[i], ground, need)) ==> found
                == wanted
        }),
{
    lemma_cover_from(ground, inks, need, wanted, behind);
    lemma_seen_is_shown();
    let found = spec_cover_from(ground, inks, need, wanted, behind);
    assert forall|i: int| 0 <= i < inks.len() implies (spec_reads_over(
        #[trigger] inks[i],
        ground,
        100,
        need,
        behind,
    ) <==> spec_contrasts(inks[i], ground, need)) by {
        lemma_solid_is_itself(inks[i], ground, need, behind);
    }
    if found < 100 && spec_can_be_behind(behind, ground) {
        lemma_tw6_more_cover_never_hurts(ground, inks, need, found, 100, behind);
    }
    if behind.darkest == ground && behind.lightest == ground {
        assert forall|shade: Rgb, seen: Rgb|
            spec_can_be_behind(behind, shade) && #[trigger] spec_seen(
                ground,
                wanted,
                shade,
                seen,
            ) implies seen == ground by {
            lemma_over_its_own_value(ground.red, wanted, seen.red);
            lemma_over_its_own_value(ground.green, wanted, seen.green);
            lemma_over_its_own_value(ground.blue, wanted, seen.blue);
        }
    }
    assert forall|less: int| wanted <= less < found implies #[trigger] spec_hides(
        ground,
        inks,
        need,
        less,
        behind,
    ) by {
        assert(!spec_all_read(ground, inks, need, less, behind));
        let i = choose|i: int|
            0 <= i < inks.len() && !spec_reads_over(#[trigger] inks[i], ground, less, need, behind);
        let (shade, seen) = choose|shade: Rgb, seen: Rgb|
            spec_can_be_behind(behind, shade) && #[trigger] spec_seen(ground, less, shade, seen)
                && !spec_contrasts(inks[i], seen, need);
        assert(spec_shows(ground, less, shade, seen));
    }
}

/// TW-5. The cover is the first one that is enough: none can do with less
/// where the one before it is not and the ground is among the shades (TW-6).
proof fn lemma_the_first_that_is_enough(
    ground: Rgb,
    inks: Seq<Rgb>,
    need: Contrast,
    from: int,
    found: int,
    behind: Behind,
)
    requires
        spec_can_be_behind(behind, ground),
        0 <= from <= found <= 100,
        from < found ==> !spec_all_read(ground, inks, need, found - 1, behind),
        found < 100 ==> spec_all_read(ground, inks, need, found, behind),
    ensures
        spec_cover(ground, inks, need, from, behind) == found,
{
    lemma_cover_from(ground, inks, need, from, behind);
    let answer = spec_cover_from(ground, inks, need, from, behind);
    if answer < found {
        lemma_tw6_more_cover_never_hurts(ground, inks, need, answer, found - 1, behind);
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
            grounds[i].behind,
        ) <==> spec_contrasts(ink, backs[i], need)) by {
            lemma_solid_is_itself(ink, grounds[i].colour, need, grounds[i].behind);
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
        forall|found: Rgb, i: int, shade: Rgb, seen: Rgb|
            spec_reads_through(found, grounds, need) && 0 <= i < grounds.len()
                && spec_can_be_behind((#[trigger] grounds[i]).behind, shade)
                && #[trigger] spec_shows(grounds[i].colour, spec_percent(grounds[i]), shade, seen)
                ==> #[trigger] spec_contrasts(found, seen, need),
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
        spec_grey(end) == spec_darkest(
            grounds[at].colour,
            spec_percent(grounds[at]),
            grounds[at].behind,
        ) || spec_grey(end) == spec_lightest(
            grounds[at].colour,
            spec_percent(grounds[at]),
            grounds[at].behind,
        ),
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
        lemma_tw4_the_two_ends_decide(
            spec_grey(grey),
            ground.colour,
            spec_percent(ground),
            need,
            ground.behind,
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
        spec_grey(darkest) == spec_darkest(ground.colour, spec_percent(ground), ground.behind),
        spec_grey(lightest) == spec_lightest(ground.colour, spec_percent(ground), ground.behind),
        spec_contrasts(spec_grey(grey), spec_grey(darkest), need),
        spec_contrasts(spec_grey(grey), spec_grey(lightest), need),
    ensures
        spec_reads_through(spec_grey(grey), seq![ground], need),
{
    lemma_tw4_the_two_ends_decide(
        spec_grey(grey),
        ground.colour,
        spec_percent(ground),
        need,
        ground.behind,
    );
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
            let drawn = |wanted: Effect, can: Can|
                spec_drawn(wanted, false, false, Transparency::On, can);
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
                false,
                Transparency::Unknown,
                new_windows,
            ) is Wallpaper
            &&& spec_drawn(Effect::Blur, false, false, Transparency::Unknown, blur_alone) is Blur
            &&& spec_drawn(Effect::Wallpaper, false, false, Transparency::Off, new_windows) is Solid
            &&& spec_drawn(
                Effect::Wallpaper,
                true,
                false,
                Transparency::On,
                new_windows,
            ) is Solid
            // A picture hides what is behind the window.
            &&& spec_drawn(Effect::Wallpaper, false, true, Transparency::On, new_windows) is Solid
            &&& spec_drawn(Effect::Blur, false, true, Transparency::On, blur_alone) is Solid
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

/// TW-4. An ink reads whichever shade is behind exactly when it has the
/// contrast on the darkest and on the lightest colour that can be seen and is
/// no lighter than the one, or no darker than the other. An ink between the
/// two is hidden by some shade behind, however few there are.
pub proof fn lemma_tw4_the_two_ends_decide(
    ink: Rgb,
    ground: Rgb,
    percent: int,
    need: Contrast,
    behind: Behind,
)
    requires
        0 <= percent <= 100,
    ensures
        spec_reads_over(ink, ground, percent, need, behind) <==> ({
            let darkest = spec_darkest(ground, percent, behind);
            let lightest = spec_lightest(ground, percent, behind);
            &&& spec_contrasts(ink, darkest, need)
            &&& spec_contrasts(ink, lightest, need)
            &&& spec_luminance(ink) <= spec_luminance(darkest) || spec_luminance(ink)
                >= spec_luminance(lightest)
        }),
{
    let darkest = spec_darkest(ground, percent, behind);
    let lightest = spec_lightest(ground, percent, behind);
    lemma_the_ends_are_in_order(ground, percent, behind);
    if spec_reads_over(ink, ground, percent, need, behind) {
        assert forall|seen: Rgb| #[trigger]
            spec_within(seen, darkest, lightest) implies spec_contrasts(ink, seen, need) by {
            lemma_what_can_be_seen(ground, percent, seen, behind);
        }
        if spec_luminance(ink) >= spec_luminance(darkest) {
            lemma_no_step_changes_sides(ink, darkest, lightest, need, 255);
        }
    }
    if spec_reads_between(ink, darkest, lightest, need) {
        assert forall|shade: Rgb, seen: Rgb|
            spec_can_be_behind(behind, shade) && #[trigger] spec_seen(
                ground,
                percent,
                shade,
                seen,
            ) implies spec_contrasts(ink, seen, need) by {
            lemma_what_can_be_seen(ground, percent, seen, behind);
            lemma_beside_the_two(ink, darkest, lightest, need, seen);
        }
    }
}

/// TW-4. An ink that reads whichever shade is behind has the contrast on
/// every colour between the darkest and the lightest, channel by channel. So
/// the answer holds for a system that rounds in some other way, as long as it
/// shows no channel outside the two. A picture that is drawn at another size
/// has colours between its own in the same way.
pub proof fn lemma_tw4_anything_between_can_be_seen(
    ink: Rgb,
    ground: Rgb,
    percent: int,
    need: Contrast,
    seen: Rgb,
    behind: Behind,
)
    requires
        0 <= percent <= 100,
        spec_reads_over(ink, ground, percent, need, behind),
        percent * ground.red + (100 - percent) * spec_darkest_behind(behind).red - 100 < 100
            * seen.red < percent * ground.red + (100 - percent) * spec_lightest_behind(behind).red
            + 100,
        percent * ground.green + (100 - percent) * spec_darkest_behind(behind).green - 100 < 100
            * seen.green < percent * ground.green + (100 - percent) * spec_lightest_behind(
            behind,
        ).green + 100,
        percent * ground.blue + (100 - percent) * spec_darkest_behind(behind).blue - 100 < 100
            * seen.blue < percent * ground.blue + (100 - percent) * spec_lightest_behind(
            behind,
        ).blue + 100,
    ensures
        spec_contrasts(ink, seen, need),
{
    let least = spec_darkest_behind(behind);
    let greatest = spec_lightest_behind(behind);
    lemma_between_the_ends(ground.red, percent, least.red, least.red, greatest.red);
    lemma_between_the_ends(ground.green, percent, least.green, least.green, greatest.green);
    lemma_between_the_ends(ground.blue, percent, least.blue, least.blue, greatest.blue);
    lemma_what_can_be_seen(ground, percent, seen, behind);
}

/// TW-4, in values. Without a cover nothing can be read over anything at
/// all, whatever the ink, though `#767676` has 4.5:1 on black and on white. A
/// solid ground is itself.
pub proof fn lemma_tw4_a_middle_grey_is_hidden(
    ink: Rgb,
    ground: Rgb,
    need: Contrast,
    behind: Behind,
)
    ensures
        ({
            let grey = |v: u8| Rgb { red: v, green: v, blue: v };
            &&& spec_contrasts(grey(0x76), grey(0), Contrast::FourAndAHalf)
            &&& spec_contrasts(grey(0x76), grey(255), Contrast::FourAndAHalf)
        }),
        !spec_reads_over(ink, ground, 0, need, ANYTHING),
        spec_reads_over(ink, ground, 100, need, behind) <==> spec_contrasts(ink, ground, need),
{
    lemma_hs7_linear_under_see_through_surfaces();
    lemma_greys_contrast(0x76, 0, Contrast::FourAndAHalf);
    lemma_greys_contrast(0x76, 255, Contrast::FourAndAHalf);
    lemma_solid_is_itself(ink, ground, need, behind);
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
spec fn spec_reads_by_channels(ink: Rgb, ground: Rgb, percent: int, behind: Behind) -> bool {
    2 * spec_light(ink) >= 9 * spec_light(spec_lightest(ground, percent, behind)) || 2 * spec_light(
        spec_darkest(ground, percent, behind),
    ) >= 9 * spec_light(ink)
}

/// TW-4. One ink under a cover at 4.5:1, by the channels of the two ends.
proof fn lemma_by_channels(ground: Rgb, ink: Rgb, percent: int, behind: Behind)
    requires
        0 <= percent <= 100,
    ensures
        spec_all_read(ground, seq![ink], Contrast::FourAndAHalf, percent, behind)
            <==> spec_reads_by_channels(ink, ground, percent, behind),
{
    let darkest = spec_darkest(ground, percent, behind);
    let lightest = spec_lightest(ground, percent, behind);
    lemma_the_ends_are_in_order(ground, percent, behind);
    lemma_hs7_luminance_rises(darkest, lightest);
    lemma_hs7_luminance_lies_between_black_and_white(ink);
    lemma_contrasts_are(ink, darkest, Contrast::FourAndAHalf);
    lemma_contrasts_are(ink, lightest, Contrast::FourAndAHalf);
    lemma_hs7_the_luminance_by_channels(ink);
    lemma_hs7_the_luminance_by_channels(darkest);
    lemma_hs7_the_luminance_by_channels(lightest);
    lemma_tw4_the_two_ends_decide(ink, ground, percent, Contrast::FourAndAHalf, behind);
    assert(seq![ink][0] == ink);
}

/// TW-5. One ink needs `found` percent at 4.5:1, by what is seen at that
/// percentage and at one less.
proof fn lemma_one_ink_needs(ground: Rgb, ink: Rgb, found: int, behind: Behind)
    requires
        spec_can_be_behind(behind, ground),
        0 < found <= 100,
        found < 100 ==> spec_reads_by_channels(ink, ground, found, behind),
        !spec_reads_by_channels(ink, ground, found - 1, behind),
    ensures
        spec_cover(ground, seq![ink], Contrast::FourAndAHalf, 0, behind) == found,
{
    lemma_by_channels(ground, ink, found, behind);
    lemma_by_channels(ground, ink, found - 1, behind);
    lemma_the_first_that_is_enough(ground, seq![ink], Contrast::FourAndAHalf, 0, found, behind);
}

/// TW-5, in values: the examples on `#161a1c`, over anything.
proof fn lemma_covers_on_the_dark_ground()
    ensures
        ({
            let dark = Rgb { red: 0x16, green: 0x1a, blue: 0x1c };
            let on_dark = Rgb { red: 0xa8, green: 0xb3, blue: 0xb7 };
            let white = Rgb { red: 255, green: 255, blue: 255 };
            let text = Contrast::FourAndAHalf;
            &&& spec_cover(dark, seq![on_dark], text, 0, ANYTHING) == 82
            &&& spec_cover(dark, seq![on_dark], text, 82, ANYTHING) == 82
            &&& spec_cover(dark, seq![on_dark], text, 90, ANYTHING) == 90
            &&& spec_cover(dark, seq![white, on_dark], text, 0, ANYTHING) == 82
        }),
{
    let dark = Rgb { red: 0x16, green: 0x1a, blue: 0x1c };
    let on_dark = Rgb { red: 0xa8, green: 0xb3, blue: 0xb7 };
    let white = Rgb { red: 255, green: 255, blue: 255 };
    let text = Contrast::FourAndAHalf;
    lemma_hs7_linear_under_see_through_surfaces();
    lemma_one_ink_needs(dark, on_dark, 82, ANYTHING);
    lemma_by_channels(dark, on_dark, 82, ANYTHING);
    lemma_tw6_more_cover_never_hurts(dark, seq![on_dark], text, 82, 90, ANYTHING);
    // White and the ink together: the ink decides.
    let both = seq![white, on_dark];
    lemma_by_channels(dark, on_dark, 81, ANYTHING);
    lemma_by_channels(dark, white, 82, ANYTHING);
    assert(seq![white][0] == white && seq![on_dark][0] == on_dark);
    lemma_the_first_that_is_enough(dark, both, text, 0, 82, ANYTHING);
}

/// TW-5, in values, at 4.5:1 over anything. `#a8b3b7` on `#161a1c` needs 82
/// percent, and `#4a5559` on `#f5f7f8` 81; white on black needs 54. White has
/// 4.5:1 on `#767676`, and on nothing lighter, so that ground has to be
/// solid; and it has not on `#777777`, which is answered as solid too.
/// `#767676` on black has 4.5:1 over black and over white with no cover at
/// all and needs 99. What is wanted counts where it is more.
pub proof fn lemma_tw5_covers_in_values()
    ensures
        ({
            let grey = |v: u8| Rgb { red: v, green: v, blue: v };
            let dark = Rgb { red: 0x16, green: 0x1a, blue: 0x1c };
            let on_dark = Rgb { red: 0xa8, green: 0xb3, blue: 0xb7 };
            let light = Rgb { red: 0xf5, green: 0xf7, blue: 0xf8 };
            let on_light = Rgb { red: 0x4a, green: 0x55, blue: 0x59 };
            let text = Contrast::FourAndAHalf;
            &&& spec_cover(dark, seq![on_dark], text, 0, ANYTHING) == 82
            &&& spec_cover(dark, seq![on_dark], text, 82, ANYTHING) == 82
            &&& spec_cover(dark, seq![on_dark], text, 90, ANYTHING) == 90
            &&& spec_cover(light, seq![on_light], text, 0, ANYTHING) == 81
            &&& spec_cover(grey(0), seq![grey(255)], text, 0, ANYTHING) == 54
            &&& spec_cover(dark, seq![grey(255), on_dark], text, 0, ANYTHING) == 82
            &&& spec_cover(grey(0x76), seq![grey(255)], text, 0, ANYTHING) == 100
            &&& spec_contrasts(grey(255), grey(0x76), text)
            &&& spec_cover(grey(0x77), seq![grey(255)], text, 0, ANYTHING) == 100
            &&& !spec_contrasts(grey(255), grey(0x77), text)
            &&& spec_cover(grey(0), seq![grey(0x76)], text, 0, ANYTHING) == 99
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
    lemma_one_ink_needs(light, on_light, 81, ANYTHING);
    lemma_one_ink_needs(grey(0), grey(255), 54, ANYTHING);
    lemma_one_ink_needs(grey(0), grey(0x76), 99, ANYTHING);
    lemma_one_ink_needs(grey(0x76), grey(255), 100, ANYTHING);
    lemma_one_ink_needs(grey(0x77), grey(255), 100, ANYTHING);
    lemma_hs7_the_luminance_by_channels(grey(255));
    lemma_hs7_the_luminance_by_channels(grey(0x76));
    lemma_hs7_the_luminance_by_channels(grey(0x77));
    lemma_contrasts_are(grey(255), grey(0x76), text);
    lemma_contrasts_are(grey(255), grey(0x77), text);
}

/// TW-6. A greater cover never hides what can be read under a lower one,
/// where the ground is among the shades behind, as it is among all colours.
/// Elsewhere it can (`lemma_tw6_a_ground_outside_the_shades`).
pub proof fn lemma_tw6_more_cover_never_hurts(
    ground: Rgb,
    inks: Seq<Rgb>,
    need: Contrast,
    percent: int,
    more: int,
    behind: Behind,
)
    requires
        spec_can_be_behind(behind, ground),
        0 <= percent <= more <= 100,
        spec_all_read(ground, inks, need, percent, behind),
    ensures
        spec_all_read(ground, inks, need, more, behind),
{
    assert forall|i: int| 0 <= i < inks.len() implies spec_reads_over(
        #[trigger] inks[i],
        ground,
        more,
        need,
        behind,
    ) by {
        assert forall|shade: Rgb, seen: Rgb|
            spec_can_be_behind(behind, shade) && #[trigger] spec_seen(
                ground,
                more,
                shade,
                seen,
            ) implies spec_contrasts(inks[i], seen, need) by {
            lemma_what_can_be_seen(ground, more, seen, behind);
            let least = spec_darkest_behind(behind);
            let greatest = spec_lightest_behind(behind);
            lemma_between_the_ends(ground.red, more, least.red, least.red, greatest.red);
            lemma_between_the_ends(ground.green, more, least.green, least.green, greatest.green);
            lemma_between_the_ends(ground.blue, more, least.blue, least.blue, greatest.blue);
            lemma_more_cover_shows_less(ground.red, percent, more, least.red, greatest.red);
            lemma_more_cover_shows_less(ground.green, percent, more, least.green, greatest.green);
            lemma_more_cover_shows_less(ground.blue, percent, more, least.blue, greatest.blue);
            lemma_what_can_be_seen(ground, percent, seen, behind);
        }
    }
}

/// TW-6, in values, at 4.5:1: why the ground has to be among the shades. Over
/// something all white, `#767676` can be read with no cover at all, and on
/// solid black; half covered with black the white is a grey like the ink, and
/// hides it. And `#303030`, which `#202020` hides, can be read over the white
/// as long as nothing covers it.
pub proof fn lemma_tw6_a_ground_outside_the_shades()
    ensures
        ({
            let grey = |v: u8| Rgb { red: v, green: v, blue: v };
            let white = Behind { darkest: grey(255), lightest: grey(255) };
            let text = Contrast::FourAndAHalf;
            &&& spec_all_read(grey(0), seq![grey(0x76)], text, 0, white)
            &&& !spec_all_read(grey(0), seq![grey(0x76)], text, 50, white)
            &&& spec_all_read(grey(0), seq![grey(0x76)], text, 100, white)
            &&& spec_cover(grey(0), seq![grey(0x76)], text, 0, white) == 0
            &&& !spec_contrasts(grey(0x30), grey(0x20), text)
            &&& spec_cover(grey(0x20), seq![grey(0x30)], text, 0, white) == 0
        }),
{
    let grey = |v: u8| Rgb { red: v, green: v, blue: v };
    let white = Behind { darkest: grey(255), lightest: grey(255) };
    let text = Contrast::FourAndAHalf;
    lemma_hs7_linear_under_see_through_surfaces();
    lemma_hs7_linear_over_a_picture();
    lemma_by_channels(grey(0), grey(0x76), 0, white);
    lemma_by_channels(grey(0), grey(0x76), 50, white);
    lemma_by_channels(grey(0), grey(0x76), 100, white);
    lemma_by_channels(grey(0x20), grey(0x30), 0, white);
    lemma_greys_contrast(0x30, 0x20, text);
    lemma_cover_from(grey(0), seq![grey(0x76)], text, 0, white);
    lemma_cover_from(grey(0x20), seq![grey(0x30)], text, 0, white);
}

/// TW-7 and TW-11, in values. `#767676` on a ground that is seen from black
/// to `#333333` becomes `#9b9b9b`, after 68 steps.
proof fn lemma_up_to_333333(ground: Ground)
    requires
        spec_darkest(ground.colour, spec_percent(ground), ground.behind) == spec_grey(0),
        spec_lightest(ground.colour, spec_percent(ground), ground.behind) == spec_grey(0x33),
    ensures
        spec_readable_through(spec_grey(0x76), seq![ground], Contrast::FourAndAHalf) == Some(
            spec_grey(0x9b),
        ),
{
    let text = Contrast::FourAndAHalf;
    lemma_hs7_linear_under_see_through_surfaces();
    lemma_greys_contrast(0, 0x33, text);
    lemma_greys_contrast(0x9a, 0x33, text);
    lemma_greys_contrast(0x9b, 0x33, text);
    lemma_greys_contrast(0x9b, 0, text);
    lemma_greys_hidden(seq![ground], 0, text, 0x33, 0, 0x9a);
    lemma_tk6_a_grey_stays_a_grey(0x76, Pole::White, 67);
    lemma_tk6_a_grey_stays_a_grey(0x76, Pole::Black, 67);
    lemma_greys_passed(0x76, seq![ground], text, 0, 0x9a, 68);
    lemma_tk6_a_grey_stays_a_grey(0x76, Pole::White, 68);
    lemma_a_grey_reads(0x9b, ground, text, 0, 0x33);
}

/// TW-7 and TW-11, in values. `#888888` on a ground that is seen from
/// `#cccccc` to white becomes `#565656`, after 93 steps.
proof fn lemma_down_to_cccccc(ground: Ground)
    requires
        spec_darkest(ground.colour, spec_percent(ground), ground.behind) == spec_grey(0xcc),
        spec_lightest(ground.colour, spec_percent(ground), ground.behind) == spec_grey(255),
    ensures
        spec_readable_through(spec_grey(0x88), seq![ground], Contrast::FourAndAHalf) == Some(
            spec_grey(0x56),
        ),
{
    let text = Contrast::FourAndAHalf;
    lemma_hs7_linear_under_see_through_surfaces();
    lemma_greys_contrast(0x57, 0xcc, text);
    lemma_greys_contrast(255, 0xcc, text);
    lemma_greys_contrast(0x56, 0xcc, text);
    lemma_greys_contrast(0x56, 255, text);
    lemma_greys_hidden(seq![ground], 0, text, 0xcc, 0x57, 255);
    lemma_tk6_a_grey_stays_a_grey(0x88, Pole::White, 92);
    lemma_tk6_a_grey_stays_a_grey(0x88, Pole::Black, 92);
    lemma_greys_passed(0x88, seq![ground], text, 0x57, 255, 93);
    lemma_tk6_a_grey_stays_a_grey(0x88, Pole::White, 93);
    lemma_tk6_a_grey_stays_a_grey(0x88, Pole::Black, 93);
    assert(spec_hidden(spec_mix_channel(0x88, Pole::White, 93), seq![ground], text));
    lemma_a_grey_reads(0x56, ground, text, 0xcc, 255);
}

/// TW-7, in values, at 4.5:1 over anything. `#767676` on black stays as it is
/// where the black is solid, becomes `#9b9b9b` where it covers 80 percent
/// and `#fefefe` at 54, and nothing can be read at 53. `#888888` on white
/// becomes `#767676` where the white is solid, and `#565656` at 80. On black
/// and on white at 80 percent together nothing can be read.
pub proof fn lemma_tw7_colours_in_values()
    ensures
        ({
            let grey = |v: u8| Rgb { red: v, green: v, blue: v };
            let black = |cover: u8| Ground { colour: grey(0), cover, behind: ANYTHING };
            let white = |cover: u8| Ground { colour: grey(255), cover, behind: ANYTHING };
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
    let black = |cover: u8| Ground { colour: grey(0), cover, behind: ANYTHING };
    let white = |cover: u8| Ground { colour: grey(255), cover, behind: ANYTHING };
    let text = Contrast::FourAndAHalf;
    lemma_hs7_linear_under_see_through_surfaces();
    // Solid grounds.
    lemma_no_step_is_the_colour(grey(0x76));
    lemma_greys_contrast(0x76, 0, text);
    lemma_solid_is_itself(grey(0x76), grey(0), text, ANYTHING);
    lemma_tk8_greys_in_values();
    lemma_solid_grounds(grey(0x88), seq![white(100)], text, 0);
    lemma_tk8_a_step_of_the_search(grey(0x88), seq![grey(255)], text, 0);
    assert(spec_colours(seq![white(100)]) =~= seq![grey(255)]);
    // Black at 80 percent can be seen up to `#333333`.
    lemma_greys_contrast(0, 0x33, text);
    lemma_greys_contrast(0x9a, 0x33, text);
    assert(spec_darkest_behind(ANYTHING) == grey(0) && spec_lightest_behind(ANYTHING) == grey(255));
    assert(spec_darkest(grey(0), 80, ANYTHING) == spec_grey(0));
    assert(spec_lightest(grey(0), 80, ANYTHING) == spec_grey(0x33));
    lemma_up_to_333333(black(80));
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
    // White at 80 percent can be seen down to `#cccccc`.
    lemma_greys_contrast(0x57, 0xcc, text);
    lemma_greys_contrast(255, 0xcc, text);
    assert(spec_darkest(grey(255), 80, ANYTHING) == spec_grey(0xcc));
    assert(spec_lightest(grey(255), 80, ANYTHING) == spec_grey(255));
    lemma_down_to_cccccc(white(80));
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
/// change at that cover or on the solid ground, nor at any cover between the
/// two where the ground is among the shades behind.
pub proof fn lemma_tw7_a_mark_among_the_inks_stays(
    ground: Rgb,
    inks: Seq<Rgb>,
    need: Contrast,
    wanted: int,
    mark: int,
    cover: u8,
    behind: Behind,
)
    requires
        0 <= wanted,
        0 <= mark < inks.len(),
        forall|i: int| 0 <= i < inks.len() ==> spec_contrasts(#[trigger] inks[i], ground, need),
        spec_cover(ground, inks, need, wanted, behind) <= cover,
        spec_cover(ground, inks, need, wanted, behind) == cover || cover >= 100
            || spec_can_be_behind(behind, ground),
    ensures
        spec_readable_through(inks[mark], seq![Ground { colour: ground, cover, behind }], need)
            == Some(inks[mark]),
{
    let grounds = seq![Ground { colour: ground, cover, behind }];
    let percent = spec_percent(grounds[0]);
    let found = spec_cover(ground, inks, need, wanted, behind);
    lemma_what_a_cover_does(ground, inks, need, wanted, behind);
    lemma_cover_from(ground, inks, need, wanted, behind);
    if spec_can_be_behind(behind, ground) {
        lemma_tw6_more_cover_never_hurts(ground, inks, need, found, percent, behind);
    }
    lemma_solid_is_itself(inks[mark], ground, need, behind);
    assert(spec_reads_over(inks[mark], ground, percent, need, behind));
    assert(spec_reads_through(inks[mark], grounds, need));
    lemma_no_step_is_the_colour(inks[mark]);
}

/// TW-9, in values. Any colour can be behind where anything can. One shade
/// alone is itself and nothing else. `#321420` to `#643c20` has the reds from
/// 50 to 100, the greens from 20 to 60 and one blue. Where the two are crossed
/// in a channel, that channel can have any value and the others are as they
/// were; so the picture without a pixel, whose darkest is still white and
/// whose lightest is still black, can be anything.
pub proof fn lemma_tw9_shades_in_values(shade: Rgb, one: Rgb)
    ensures
        ({
            let rgb = |red: u8, green: u8, blue: u8| Rgb { red, green, blue };
            let can = |darkest: Rgb, lightest: Rgb|
                spec_can_be_behind(Behind { darkest, lightest }, shade);
            &&& spec_can_be_behind(ANYTHING, shade)
            &&& can(one, one) <==> shade == one
            &&& can(rgb(50, 20, 32), rgb(100, 60, 32)) <==> 50 <= shade.red <= 100 && 20
                <= shade.green <= 60 && shade.blue == 32
            &&& can(rgb(100, 20, 32), rgb(50, 60, 32)) <==> 20 <= shade.green <= 60 && shade.blue
                == 32
            &&& can(rgb(255, 255, 255), rgb(0, 0, 0))
        }),
{
}

/// TW-9. The darkest and the lightest shade are themselves among the shades,
/// and no shade lies outside the two in any channel.
pub proof fn lemma_tw9_the_ends_of_the_shades(behind: Behind, shade: Rgb)
    ensures
        ({
            let least = spec_darkest_behind(behind);
            let greatest = spec_lightest_behind(behind);
            &&& spec_can_be_behind(behind, least)
            &&& spec_can_be_behind(behind, greatest)
            &&& spec_can_be_behind(behind, shade) <==> {
                &&& least.red <= shade.red <= greatest.red
                &&& least.green <= shade.green <= greatest.green
                &&& least.blue <= shade.blue <= greatest.blue
            }
        }),
{
}

/// TW-9 with TW-4. Over anything, an ink reads when it has the contrast on
/// what is seen for every colour behind: the rule as it was before pictures.
pub proof fn lemma_tw9_over_anything(ink: Rgb, ground: Rgb, percent: int, need: Contrast)
    ensures
        spec_reads_over(ink, ground, percent, need, ANYTHING) <==> forall|shade: Rgb, seen: Rgb|
         #[trigger]
            spec_shows(ground, percent, shade, seen) ==> spec_contrasts(ink, seen, need),
{
    lemma_seen_is_shown();
    assert forall|shade: Rgb| #[trigger] spec_can_be_behind(ANYTHING, shade) by {}
    if spec_reads_over(ink, ground, percent, need, ANYTHING) {
        assert forall|shade: Rgb, seen: Rgb| #[trigger]
            spec_shows(ground, percent, shade, seen) implies spec_contrasts(ink, seen, need) by {
            assert(spec_can_be_behind(ANYTHING, shade));
            assert(spec_seen(ground, percent, shade, seen));
        }
    }
    if forall|shade: Rgb, seen: Rgb| #[trigger]
        spec_shows(ground, percent, shade, seen) ==> spec_contrasts(ink, seen, need) {
        assert forall|shade: Rgb, seen: Rgb|
            spec_can_be_behind(ANYTHING, shade) && #[trigger] spec_seen(
                ground,
                percent,
                shade,
                seen,
            ) implies spec_contrasts(ink, seen, need) by {
            assert(spec_shows(ground, percent, shade, seen));
        }
    }
}

/// TW-10. Of two sets of shades the one within the other has no greater
/// cover.
proof fn lemma_a_part_needs_no_more(
    ground: Rgb,
    inks: Seq<Rgb>,
    need: Contrast,
    wanted: int,
    fewer: Behind,
    more: Behind,
)
    requires
        forall|shade: Rgb| #[trigger]
            spec_can_be_behind(fewer, shade) ==> spec_can_be_behind(more, shade),
    ensures
        spec_cover(ground, inks, need, wanted, fewer) <= spec_cover(
            ground,
            inks,
            need,
            wanted,
            more,
        ),
{
    lemma_cover_from(ground, inks, need, wanted, fewer);
    lemma_cover_from(ground, inks, need, wanted, more);
    let enough = spec_cover_from(ground, inks, need, wanted, more);
    if enough < 100 {
        assert forall|i: int| 0 <= i < inks.len() implies spec_reads_over(
            #[trigger] inks[i],
            ground,
            enough,
            need,
            fewer,
        ) by {
            assert(spec_reads_over(inks[i], ground, enough, need, more));
        }
        assert(spec_all_read(ground, inks, need, enough, fewer));
    }
}

/// TW-10. Where fewer shades can be behind, the cover is never greater. So
/// it is greatest over anything.
pub proof fn lemma_tw10_fewer_shades_never_need_more(
    ground: Rgb,
    inks: Seq<Rgb>,
    need: Contrast,
    wanted: int,
    fewer: Behind,
    more: Behind,
)
    requires
        forall|shade: Rgb| #[trigger]
            spec_can_be_behind(fewer, shade) ==> spec_can_be_behind(more, shade),
    ensures
        spec_cover(ground, inks, need, wanted, fewer) <= spec_cover(
            ground,
            inks,
            need,
            wanted,
            more,
        ) <= spec_cover(ground, inks, need, wanted, ANYTHING),
{
    lemma_a_part_needs_no_more(ground, inks, need, wanted, fewer, more);
    lemma_a_part_needs_no_more(ground, inks, need, wanted, more, ANYTHING);
}

/// TW-10. What has the ground's own colour and no other needs no cover above
/// the one wanted, for inks that can be read on the ground.
pub proof fn lemma_tw10_its_own_colour_needs_no_cover(
    ground: Rgb,
    inks: Seq<Rgb>,
    need: Contrast,
    wanted: int,
)
    requires
        0 <= wanted <= 100,
        forall|i: int| 0 <= i < inks.len() ==> spec_contrasts(#[trigger] inks[i], ground, need),
    ensures
        spec_cover(ground, inks, need, wanted, Behind { darkest: ground, lightest: ground })
            == wanted,
{
    let itself = Behind { darkest: ground, lightest: ground };
    lemma_what_a_cover_does(ground, inks, need, wanted, itself);
}

/// TW-10, in values. An ink that reads at `enough` percent is answered with
/// every cover from there on that is wanted.
proof fn lemma_what_is_wanted_counts(
    ground: Rgb,
    ink: Rgb,
    enough: int,
    wanted: int,
    behind: Behind,
)
    requires
        spec_can_be_behind(behind, ground),
        0 <= enough <= wanted <= 100,
        spec_reads_by_channels(ink, ground, enough, behind),
    ensures
        spec_cover(ground, seq![ink], Contrast::FourAndAHalf, wanted, behind) == wanted,
{
    let text = Contrast::FourAndAHalf;
    lemma_by_channels(ground, ink, enough, behind);
    lemma_tw6_more_cover_never_hurts(ground, seq![ink], text, enough, wanted, behind);
    lemma_the_first_that_is_enough(ground, seq![ink], text, wanted, wanted, behind);
}

/// TW-10, in values, at 4.5:1, on the surface of Kyubi's own theme with its
/// muted text, which is `#9caab0` on `#171b1d` in the dark scheme and
/// `#4b585e` on `#f7f9f9` in the light one. Over anything the first needs 85
/// percent, over a picture with shades from `#101010` to `#808080` 66, and
/// over a faint pattern from the surface up to `#2d363a` none. The second
/// needs 82, 62 from `#808080` to white, and none from `#dce4e5` up to the
/// surface. What is wanted counts where it is more, and shades that are
/// crossed count as anything.
pub proof fn lemma_tw10_covers_over_a_picture_in_values()
    ensures
        ({
            let grey = |v: u8| Rgb { red: v, green: v, blue: v };
            let shades = |darkest: Rgb, lightest: Rgb| Behind { darkest, lightest };
            let dark = Rgb { red: 0x17, green: 0x1b, blue: 0x1d };
            let on_dark = Rgb { red: 0x9c, green: 0xaa, blue: 0xb0 };
            let dark_pattern = Rgb { red: 0x2d, green: 0x36, blue: 0x3a };
            let light = Rgb { red: 0xf7, green: 0xf9, blue: 0xf9 };
            let on_light = Rgb { red: 0x4b, green: 0x58, blue: 0x5e };
            let light_pattern = Rgb { red: 0xdc, green: 0xe4, blue: 0xe5 };
            let on_the_dark = |wanted: int, behind: Behind|
                spec_cover(dark, seq![on_dark], Contrast::FourAndAHalf, wanted, behind);
            let on_the_light = |wanted: int, behind: Behind|
                spec_cover(light, seq![on_light], Contrast::FourAndAHalf, wanted, behind);
            &&& on_the_dark(0, ANYTHING) == 85
            &&& on_the_dark(0, shades(grey(0x10), grey(0x80))) == 66
            &&& on_the_dark(70, shades(grey(0x10), grey(0x80))) == 70
            &&& on_the_dark(0, shades(dark, dark_pattern)) == 0
            &&& on_the_dark(30, shades(dark, dark_pattern)) == 30
            &&& on_the_dark(0, shades(dark_pattern, dark)) == 85
            &&& on_the_light(0, ANYTHING) == 82
            &&& on_the_light(0, shades(grey(0x80), grey(255))) == 62
            &&& on_the_light(0, shades(light_pattern, light)) == 0
        }),
{
    let grey = |v: u8| Rgb { red: v, green: v, blue: v };
    let shades = |darkest: Rgb, lightest: Rgb| Behind { darkest, lightest };
    let dark = Rgb { red: 0x17, green: 0x1b, blue: 0x1d };
    let on_dark = Rgb { red: 0x9c, green: 0xaa, blue: 0xb0 };
    let dark_pattern = Rgb { red: 0x2d, green: 0x36, blue: 0x3a };
    let light = Rgb { red: 0xf7, green: 0xf9, blue: 0xf9 };
    let on_light = Rgb { red: 0x4b, green: 0x58, blue: 0x5e };
    let light_pattern = Rgb { red: 0xdc, green: 0xe4, blue: 0xe5 };
    lemma_hs7_linear_under_see_through_surfaces();
    lemma_hs7_linear_over_a_picture();
    lemma_one_ink_needs(dark, on_dark, 85, ANYTHING);
    lemma_one_ink_needs(dark, on_dark, 66, shades(grey(0x10), grey(0x80)));
    lemma_what_is_wanted_counts(dark, on_dark, 66, 70, shades(grey(0x10), grey(0x80)));
    lemma_what_is_wanted_counts(dark, on_dark, 0, 0, shades(dark, dark_pattern));
    lemma_what_is_wanted_counts(dark, on_dark, 0, 30, shades(dark, dark_pattern));
    lemma_one_ink_needs(dark, on_dark, 85, shades(dark_pattern, dark));
    lemma_one_ink_needs(light, on_light, 82, ANYTHING);
    lemma_one_ink_needs(light, on_light, 62, shades(grey(0x80), grey(255)));
    lemma_what_is_wanted_counts(light, on_light, 0, 0, shades(light_pattern, light));
}

/// TW-11. Where every ink that reads on some grounds reads on others too, the
/// search on those finds a colour if the first does.
proof fn lemma_found_there_too(
    colour: Rgb,
    fewer: Seq<Ground>,
    more: Seq<Ground>,
    need: Contrast,
    steps: int,
)
    requires
        forall|ink: Rgb| #[trigger]
            spec_reads_through(ink, more, need) ==> spec_reads_through(ink, fewer, need),
    ensures
        spec_through_from(colour, more, need, steps) is Some ==> spec_through_from(
            colour,
            fewer,
            need,
            steps,
        ) is Some,
    decreases 256 - steps,
{
    if 0 <= steps <= 255 {
        lemma_found_there_too(colour, fewer, more, need, steps + 1);
    }
}

/// TW-11. Where fewer shades can be behind the same grounds, a colour that
/// could be read still can, and so one is found wherever one was. As every
/// step is asked in this way, it takes no more steps (TW-7).
pub proof fn lemma_tw11_fewer_shades_lose_no_colour(
    colour: Rgb,
    fewer: Seq<Ground>,
    more: Seq<Ground>,
    need: Contrast,
)
    requires
        fewer.len() == more.len(),
        forall|i: int|
            0 <= i < fewer.len() ==> (#[trigger] fewer[i]).colour == more[i].colour
                && fewer[i].cover == more[i].cover,
        forall|i: int, shade: Rgb|
            0 <= i < fewer.len() && #[trigger] spec_can_be_behind(fewer[i].behind, shade)
                ==> spec_can_be_behind(more[i].behind, shade),
    ensures
        forall|ink: Rgb| #[trigger]
            spec_reads_through(ink, more, need) ==> spec_reads_through(ink, fewer, need),
        spec_readable_through(colour, more, need) is Some ==> spec_readable_through(
            colour,
            fewer,
            need,
        ) is Some,
{
    assert forall|ink: Rgb| #[trigger]
        spec_reads_through(ink, more, need) implies spec_reads_through(ink, fewer, need) by {
        assert forall|i: int| 0 <= i < fewer.len() implies spec_reads_over(
            ink,
            (#[trigger] fewer[i]).colour,
            spec_percent(fewer[i]),
            need,
            fewer[i].behind,
        ) by {
            let wider = more[i];
            assert(spec_reads_over(ink, wider.colour, spec_percent(wider), need, wider.behind));
        }
    }
    lemma_found_there_too(colour, fewer, more, need, 0);
}

/// TW-11, in values, at 4.5:1. `#767676` on black stays as it is where only
/// black is behind, with no cover at all. With shades up to `#333333` it
/// becomes `#9b9b9b` without a cover and `#797979` where 80 percent are
/// covered; crossed, the same shades count as anything, and that is `#9b9b9b`
/// at 80 percent (TW-7). `#888888` on white becomes `#565656` without a cover
/// where the shades go down to `#cccccc`.
pub proof fn lemma_tw11_colours_over_a_picture_in_values()
    ensures
        ({
            let grey = |v: u8| Rgb { red: v, green: v, blue: v };
            let on = |back: u8, cover: u8, darkest: u8, lightest: u8|
                seq![
                    Ground {
                        colour: grey(back),
                        cover,
                        behind: Behind { darkest: grey(darkest), lightest: grey(lightest) },
                    },
                ];
            let text = Contrast::FourAndAHalf;
            &&& spec_readable_through(grey(0x76), on(0, 0, 0, 0), text) == Some(grey(0x76))
            &&& spec_readable_through(grey(0x76), on(0, 0, 0, 0x33), text) == Some(grey(0x9b))
            &&& spec_readable_through(grey(0x76), on(0, 80, 0, 0x33), text) == Some(grey(0x79))
            &&& spec_readable_through(grey(0x76), on(0, 80, 0x33, 0), text) == Some(grey(0x9b))
            &&& spec_readable_through(grey(0x88), on(255, 0, 0xcc, 255), text) == Some(grey(0x56))
        }),
{
    let grey = |v: u8| Rgb { red: v, green: v, blue: v };
    let ground = |back: u8, cover: u8, darkest: u8, lightest: u8|
        Ground {
            colour: grey(back),
            cover,
            behind: Behind { darkest: grey(darkest), lightest: grey(lightest) },
        };
    let text = Contrast::FourAndAHalf;
    lemma_hs7_linear_under_see_through_surfaces();
    lemma_hs7_linear_over_a_picture();
    // Black alone.
    lemma_no_step_is_the_colour(grey(0x76));
    lemma_greys_contrast(0x76, 0, text);
    lemma_a_grey_reads(0x76, ground(0, 0, 0, 0), text, 0, 0);
    // Up to `#333333`: without a cover, and crossed at 80 percent.
    lemma_up_to_333333(ground(0, 0, 0, 0x33));
    lemma_up_to_333333(ground(0, 80, 0x33, 0));
    // The same shades at 80 percent can be seen up to `#0b0b0b`: 5 steps give
    // `#797979`.
    let covered = ground(0, 80, 0, 0x33);
    lemma_greys_contrast(0, 0x0b, text);
    lemma_greys_contrast(0x78, 0x0b, text);
    lemma_greys_contrast(0x79, 0x0b, text);
    lemma_greys_contrast(0x79, 0, text);
    lemma_greys_hidden(seq![covered], 0, text, 0x0b, 0, 0x78);
    lemma_tk6_a_grey_stays_a_grey(0x76, Pole::White, 4);
    lemma_tk6_a_grey_stays_a_grey(0x76, Pole::Black, 4);
    lemma_greys_passed(0x76, seq![covered], text, 0, 0x78, 5);
    lemma_tk6_a_grey_stays_a_grey(0x76, Pole::White, 5);
    lemma_a_grey_reads(0x79, covered, text, 0, 0x0b);
    // Down to `#cccccc`.
    lemma_down_to_cccccc(ground(255, 0, 0xcc, 255));
}

} // verus!
