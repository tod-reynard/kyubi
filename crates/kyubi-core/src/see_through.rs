// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! See-through surfaces: what a window is drawn with, how much of a colour
//! has to lie over something Kyubi does not control so that what is written
//! on it can be read, and the nearest colour that can be read there.
//!
//! Component 171 of [verification.md](../../../docs/verification.md),
//! properties SU-1 to SU-8, from D884, D883 and D885 and the plan
//! ([runtime-theming.md](../../../docs/plans/runtime-theming.md)).
//! The shell asks [`window_effect`] what to draw a window with, [`cover`]
//! how opaque a see-through surface has to be, and [`readable_through`] for
//! a colour that is not among the ones `cover` was asked for, such as the
//! system's accent colour.
//!
//! What lies behind may be any colour. The contrast and the mix are those of
//! [`crate::theme_lookup`] (TK-6 and TK-7), in integers.
use crate::rich_text::Rgb;
#[cfg(verus_only)]
use crate::rich_text::spec_luminance;
use crate::theme_lookup::Contrast;
#[cfg(verus_only)]
use crate::theme_lookup::{Pole, spec_contrasts, spec_mix, spec_readable};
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

/// SU-1. What a window is drawn with: solid where that is wanted or anything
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

/// SU-3. Whether a channel can be seen as `seen` where `percent` of `ground`
/// lie over `behind`: the mix of the two, rounded down or up.
pub closed spec fn spec_seen_channel(ground: u8, percent: int, behind: u8, seen: u8) -> bool {
    let hundredfold = percent * ground + (100 - percent) * behind;
    seen == hundredfold / 100 || seen == (hundredfold + 99) / 100
}

/// SU-3. Whether a colour can be seen where `percent` of `ground` lie over
/// `behind`. Each channel is rounded by itself.
pub closed spec fn spec_seen(ground: Rgb, percent: int, behind: Rgb, seen: Rgb) -> bool {
    &&& spec_seen_channel(ground.red, percent, behind.red, seen.red)
    &&& spec_seen_channel(ground.green, percent, behind.green, seen.green)
    &&& spec_seen_channel(ground.blue, percent, behind.blue, seen.blue)
}

/// SU-3, a second time: a channel as it can be seen lies less than one whole
/// step from the exact mix.
pub open spec fn spec_near(ground: u8, percent: int, behind: u8, seen: u8) -> bool {
    percent * ground + (100 - percent) * behind - 100 < 100 * seen < percent * ground + (100
        - percent) * behind + 100
}

/// SU-3, a second time: the same of a whole colour.
pub open spec fn spec_shows(ground: Rgb, percent: int, behind: Rgb, seen: Rgb) -> bool {
    &&& spec_near(ground.red, percent, behind.red, seen.red)
    &&& spec_near(ground.green, percent, behind.green, seen.green)
    &&& spec_near(ground.blue, percent, behind.blue, seen.blue)
}

/// SU-4. Whether an ink reads where `percent` of `ground` lie over something
/// unknown: it has the contrast on every colour that can be seen there,
/// whatever colour is behind.
pub closed spec fn spec_reads_over(ink: Rgb, ground: Rgb, percent: int, need: Contrast) -> bool {
    forall|behind: Rgb, seen: Rgb| #[trigger]
        spec_seen(ground, percent, behind, seen) ==> spec_contrasts(ink, seen, need)
}

/// SU-4. The darkest colour that can be seen: over black, rounded down.
pub closed spec fn spec_darkest(ground: Rgb, percent: int) -> Rgb {
    Rgb {
        red: (percent * ground.red / 100) as u8,
        green: (percent * ground.green / 100) as u8,
        blue: (percent * ground.blue / 100) as u8,
    }
}

/// SU-4. The lightest colour that can be seen: over white, rounded up.
pub closed spec fn spec_lightest(ground: Rgb, percent: int) -> Rgb {
    let channel = |c: u8| ((percent * c + (100 - percent) * 255 + 99) / 100) as u8;
    Rgb { red: channel(ground.red), green: channel(ground.green), blue: channel(ground.blue) }
}

/// SU-5. Whether every ink reads where `percent` of `ground` lie over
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

/// SU-5. The least cover from `percent` on under which every ink reads, and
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

/// SU-5. The cover for a surface that is wanted at `wanted` percent.
pub closed spec fn spec_cover(ground: Rgb, inks: Seq<Rgb>, need: Contrast, wanted: int) -> int {
    spec_cover_from(ground, inks, need, wanted)
}

/// SU-5, a second time: whether some ink cannot be read under this cover:
/// there is a colour behind and a rounding that hide it.
pub open spec fn spec_hides(ground: Rgb, inks: Seq<Rgb>, need: Contrast, percent: int) -> bool {
    exists|i: int, behind: Rgb, seen: Rgb|
        0 <= i < inks.len() && #[trigger] spec_shows(ground, percent, behind, seen)
            && !spec_contrasts(#[trigger] inks[i], seen, need)
}

/// SU-7. The cover of a ground, at most 100 percent.
pub open spec fn spec_percent(ground: Ground) -> int {
    if ground.cover <= 100 {
        ground.cover as int
    } else {
        100
    }
}

/// SU-7. Whether an ink reads on every ground, whatever is behind each.
pub closed spec fn spec_reads_through(ink: Rgb, grounds: Seq<Ground>, need: Contrast) -> bool {
    forall|i: int|
        0 <= i < grounds.len() ==> spec_reads_over(
            ink,
            (#[trigger] grounds[i]).colour,
            spec_percent(grounds[i]),
            need,
        )
}

/// SU-7. The first mix of at least `steps` steps that reads on every ground,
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

/// SU-7. The colour changed as little as it takes to be read on every
/// ground, or `None`.
pub closed spec fn spec_readable_through(
    colour: Rgb,
    grounds: Seq<Ground>,
    need: Contrast,
) -> Option<Rgb> {
    spec_through_from(colour, grounds, need, 0)
}

/// SU-7. The colours of the grounds, without their covers.
pub open spec fn spec_colours(grounds: Seq<Ground>) -> Seq<Rgb> {
    Seq::new(grounds.len(), |i: int| grounds[i].colour)
}

/// Decides what a window is drawn with. `wanted` is what the theme or the
/// user asks for, `high_contrast` whether the colour scheme in use is one of
/// high contrast, `transparency` what the operating system says of its own
/// setting, and `can` what its windows can be drawn with.
///
/// - SU-1: solid where solid is wanted, in high contrast and where the
///   system's transparency is off. Otherwise a wallpaper where the system
///   has it, else a blur where it has that, else solid; and for a blur or
///   glass a blur where it has that, else solid.
/// - SU-2: so what is drawn is always something the system can draw, and a
///   setting that is unknown forbids nothing.
/// - SU-8: the function has no precondition and never panics.
pub fn window_effect(
    wanted: Effect,
    high_contrast: bool,
    transparency: Transparency,
    can: Can,
) -> (r: Drawn)
    ensures
        r == spec_drawn(wanted, high_contrast, transparency, can),
        // SU-1 and SU-2, a second time, by what is drawn.
        r is Wallpaper <==> wanted is Wallpaper && !high_contrast && !(transparency is Off)
            && can.wallpaper,
        r is Blur <==> !high_contrast && !(transparency is Off) && can.blur && (wanted is Blur
            || wanted is Glass || (wanted is Wallpaper && !can.wallpaper)),
        // SU-2. What forbids it.
        wanted is Solid ==> r is Solid,
        high_contrast ==> r is Solid,
        transparency is Off ==> r is Solid,
        // SU-2. Only what the system can draw.
        !can.wallpaper && !can.blur ==> r is Solid,
{
    let _ = (wanted, high_contrast, transparency, can);
    Drawn::Solid
}

/// Finds how opaque a colour has to be, in percent, where it is laid over
/// something that Kyubi does not control: the desktop behind the window, a
/// picture or a grain. `ground` is that colour, `inks` the colours of what
/// is written and drawn on it, `need` the contrast that each of them has to
/// have, and `wanted` how opaque the theme or the user wants it.
///
/// - SU-3: where `p` percent of the ground lie over a colour, each channel
///   is seen as `(p * ground + (100 - p) * behind) / 100`, rounded down or
///   up.
/// - SU-4: an ink is readable at a cover when it has the contrast on every
///   colour that can be seen there, whatever colour is behind. It is not
///   enough that it has it over black and over white: an ink between the two
///   in luminance is hidden by a colour like its own.
/// - SU-5: the answer is the least cover, from `wanted` up, at which every
///   ink is readable, and 100 where there is none. Where every ink can be
///   read on the ground itself, every ink can be read at the answer. Where
///   one cannot, the answer is 100. Without an ink it is `wanted`. A
///   `wanted` of more than 100 counts as 100.
/// - SU-6: at every greater cover the inks are readable as well.
/// - SU-8: the function has no precondition and never panics.
pub fn cover(ground: Rgb, inks: &[Rgb], need: Contrast, wanted: u8) -> (r: u8)
    ensures
        r as int == spec_cover(ground, inks@, need, wanted as int),
        // SU-5. Never less opaque than wanted, and never more than 100.
        r <= 100,
        wanted <= 100 ==> wanted <= r,
        wanted > 100 ==> r == 100,
        // SU-4 and SU-5, a second time, in numbers: whatever is behind and
        // however it is rounded, every ink has the contrast on what is seen.
        r < 100 || (forall|i: int|
            0 <= i < inks@.len() ==> spec_contrasts(#[trigger] inks@[i], ground, need)) ==> forall|
            i: int,
            behind: Rgb,
            seen: Rgb,
        |
            0 <= i < inks@.len() && #[trigger] spec_shows(ground, r as int, behind, seen)
                ==> spec_contrasts(#[trigger] inks@[i], seen, need),
        // SU-5, a second time: a lower cover would leave an ink that some
        // colour behind can hide.
        forall|less: int| wanted <= less < r ==> #[trigger] spec_hides(ground, inks@, need, less),
        // SU-5. An ink that cannot be read on the ground itself.
        (exists|i: int| 0 <= i < inks@.len() && !spec_contrasts(#[trigger] inks@[i], ground, need))
            ==> r == 100,
        // SU-5. No ink.
        inks@.len() == 0 && wanted <= 100 ==> r == wanted,
{
    let _ = (ground, inks, need, wanted);
    100
}

/// Makes a colour readable on grounds that are laid over something Kyubi
/// does not control: the colour itself where it can be read on every ground,
/// whatever is behind, and otherwise the mix with white or with black that
/// can after the fewest steps of 1/255.
///
/// - SU-7: this is [`crate::theme_lookup::readable`] (TK-8), asked of every
///   colour that can be seen on each ground at its cover (SU-3, SU-4). A
///   colour that can be read is not changed; with as many steps either way
///   it is white that is mixed in; and the answer is `None` exactly when no
///   mix can be read. Grounds that are all solid give the answer of
///   `readable` for their colours. Without a ground the colour is not
///   changed. A cover of more than 100 counts as 100.
/// - SU-8: the function has no precondition and never panics.
pub fn readable_through(colour: Rgb, grounds: &[Ground], need: Contrast) -> (r: Option<Rgb>)
    ensures
        r == spec_readable_through(colour, grounds@, need),
        // SU-7, a second time, in numbers: whatever is behind and however it
        // is rounded, what is answered has the contrast on what is seen.
        r matches Some(found) ==> forall|i: int, behind: Rgb, seen: Rgb|
            0 <= i < grounds@.len() && #[trigger] spec_shows(
                (#[trigger] grounds@[i]).colour,
                spec_percent(grounds@[i]),
                behind,
                seen,
            ) ==> spec_contrasts(found, seen, need),
        // SU-7, a second time: no mix with fewer steps can be read, nor the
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
        // SU-7. Nothing exactly when no mix can be read.
        r is None <==> forall|steps: int, pole: Pole|
            0 <= steps <= 255 ==> !spec_reads_through(
                #[trigger] spec_mix(colour, pole, steps),
                grounds@,
                need,
            ),
        // SU-7. A colour that can be read is not changed.
        spec_reads_through(colour, grounds@, need) ==> r == Some(colour),
        // SU-7. Solid grounds are `readable`'s backgrounds.
        (forall|i: int| 0 <= i < grounds@.len() ==> (#[trigger] grounds@[i]).cover >= 100) ==> r
            == spec_readable(colour, spec_colours(grounds@), need),
{
    let _ = (colour, grounds, need);
    None
}

/// SU-1, in values: the plan's table. Windows from build 22621 has both,
/// from build 17763 the blur, as macOS and a Wayland desktop with the
/// protocol have, and another desktop has neither.
pub proof fn lemma_su1_the_plans_table()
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

/// SU-3. The two ways to say what can be seen are the same.
pub proof fn lemma_su3_seen_is_less_than_a_step_away(
    ground: Rgb,
    percent: int,
    behind: Rgb,
    seen: Rgb,
)
    ensures
        spec_seen(ground, percent, behind, seen) <==> spec_shows(ground, percent, behind, seen),
{
}

/// SU-3, in values. 82 percent of 22 over black are 18.04 and over white
/// 63.94, so 18 or 19 and 63 or 64; half of 50 and of 100 are 75 and nothing
/// else; a cover of 100 shows the ground alone, and one of 0 what is behind.
pub proof fn lemma_su3_seen_in_values(seen: u8, any: u8, other: u8)
    ensures
        spec_seen_channel(22, 82, 0, seen) <==> seen == 18 || seen == 19,
        spec_seen_channel(22, 82, 255, seen) <==> seen == 63 || seen == 64,
        spec_seen_channel(50, 50, 100, seen) <==> seen == 75,
        spec_seen_channel(any, 100, other, seen) <==> seen == any,
        spec_seen_channel(any, 0, other, seen) <==> seen == other,
{
}

/// SU-4. An ink reads whatever is behind exactly when it has the contrast on
/// the darkest and on the lightest colour that can be seen and is no lighter
/// than the one, or no darker than the other. An ink between the two is
/// hidden by some colour behind.
pub proof fn lemma_su4_black_and_white_decide(ink: Rgb, ground: Rgb, percent: int, need: Contrast)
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
}

/// SU-4. An ink that reads whatever is behind has the contrast on every
/// colour between the darkest and the lightest, channel by channel. So the
/// answer holds for a system that rounds in some other way, as long as it
/// shows no channel outside the two.
pub proof fn lemma_su4_anything_between_can_be_seen(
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
}

/// SU-4, in values. Without a cover nothing can be read, whatever the ink,
/// though `#767676` has 4.5:1 on black and on white. A solid ground is
/// itself.
pub proof fn lemma_su4_a_middle_grey_is_hidden(ink: Rgb, ground: Rgb, need: Contrast)
    ensures
        ({
            let grey = |v: u8| Rgb { red: v, green: v, blue: v };
            &&& spec_contrasts(grey(0x76), grey(0), Contrast::FourAndAHalf)
            &&& spec_contrasts(grey(0x76), grey(255), Contrast::FourAndAHalf)
        }),
        !spec_reads_over(ink, ground, 0, need),
        spec_reads_over(ink, ground, 100, need) <==> spec_contrasts(ink, ground, need),
{
}

/// SU-5, in values, at 4.5:1. `#a8b3b7` on `#161a1c` needs 82 percent, and
/// `#4a5559` on `#f5f7f8` 81; white on black needs 54. White has 4.5:1 on
/// `#767676`, and on nothing lighter, so that ground has to be solid; and it
/// has not on `#777777`, which is answered as solid too. `#767676` on black
/// has 4.5:1 over black and over white with no cover at all and needs 99.
/// What is wanted counts where it is more.
pub proof fn lemma_su5_covers_in_values()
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
}

/// SU-6. A greater cover never hides what can be read under a lower one.
pub proof fn lemma_su6_more_cover_never_hurts(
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
}

/// SU-7, in values, at 4.5:1. `#767676` on black stays as it is where the
/// black is solid, becomes `#9b9b9b` where it covers 80 percent and
/// `#fefefe` at 54, and nothing can be read at 53. `#888888` on white
/// becomes `#767676` where the white is solid, and `#565656` at 80. On black
/// and on white at 80 percent together nothing can be read.
pub proof fn lemma_su7_colours_in_values()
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
}

/// SU-7 with SU-5, and Q1172. A mark that is among the inks a cover was
/// found for, each of which can be read on the ground itself, needs no
/// change at that cover or at a greater one.
pub proof fn lemma_su7_a_mark_among_the_inks_stays(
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
}

} // verus!
