// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! See-through surfaces: what a window is drawn with, how opaque each part of
//! it is wanted, how much of a colour has to lie over something Kyubi does
//! not control so that what is written on it can be read, how strong a grain
//! may lie on that, what can be seen there then, and the nearest colour that
//! can be read there.
//!
//! Component 171 of [verification.md](../../../docs/verification.md),
//! properties TW-1 to TW-16, from D883 to D885, D1002, D1004, D1008 and D1133
//! and the plan
//! ([runtime-theming.md](../../../docs/plans/runtime-theming.md)).
//! The shell asks [`window_effect`] what to draw a window with, [`parts`] and
//! [`panel_opacity`] how opaque each part is wanted, [`overlays`] how opaque
//! what opens over the parts is wanted, [`cover`] how opaque a
//! see-through surface has to be, [`grain`] how strong a grain may be on it,
//! and [`readable_through`] for a colour that is not among the ones `cover`
//! was asked for, such as the system's accent colour. What lies on a surface
//! and is see-through itself, or stands on one that has a grain, has what
//! [`seen`] answers for that surface behind it.
//!
//! What lies behind may be any colour ([`ANYTHING`]), as the desktop is, or
//! one of the shades of a picture ([`Behind`]). The contrast and the mix are
//! those of [`crate::theme_lookup`] (TV-6 and TV-7), in integers.
use crate::rich_text::{Rgb, luminance};
#[cfg(verus_only)]
use crate::rich_text::{
    lemma_hs7_linear_over_a_picture, lemma_hs7_linear_under_a_grain,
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
    /// The desktop's wallpaper, tinted: Windows 11's Mica (D1222).
    Mica,
    /// The same with a stronger tint: Mica Alt.
    MicaAlt,
    /// What lies behind the window, blurred, as Windows does it: Acrylic.
    Acrylic,
    /// What lies behind the window, blurred, as macOS does it: vibrancy.
    Vibrancy,
    /// Liquid Glass of macOS 26, which is drawn as vibrancy for now.
    LiquidGlass,
    /// What lies behind the window, blurred, however the system does it.
    Blur,
    /// What lies behind the window, as it is (D1008).
    Clear,
}

/// Which effect is wanted, and how firmly (D1008).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Wanted {
    /// The effect.
    pub effect: Effect,
    /// Whether the user, a session or a policy set the effect, and not the
    /// theme or a default.
    pub own: bool,
    /// Whether it is wanted in high contrast too, as
    /// `appearance.window.in_high_contrast` says.
    pub in_high_contrast: bool,
}

/// What the operating system says of its own setting for transparency.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Transparency {
    /// See-through windows are wanted.
    On,
    /// See-through windows are not wanted, or the system has such a setting
    /// and it could not be read.
    Off,
    /// The system has no such setting.
    Unknown,
}

/// What this system's windows can be drawn with, besides a solid colour.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Can {
    /// Whether it can draw the wallpaper, with either tint.
    pub mica: bool,
    /// Whether it can blur what lies behind.
    pub blur: bool,
    /// Whether it can show what lies behind as it is.
    pub clear: bool,
}

/// What a window is drawn with.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Drawn {
    /// One solid colour.
    Solid,
    /// The desktop's wallpaper, tinted.
    Mica,
    /// The same with a stronger tint.
    MicaAlt,
    /// What lies behind the window, blurred.
    Blur,
    /// What lies behind the window, as it is.
    Clear,
}

/// How opaque the parts of a window are to be, in percent, as the settings
/// `appearance.window` have it (D1008). `None` is `auto`. More than 100
/// counts as 100.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Opacities {
    /// The window bar and the status bar, and what `auto` may stand for:
    /// `opacity`.
    pub all: u8,
    /// The navigator in a dock: `navigator_opacity`.
    pub navigator: Option<u8>,
    /// Every other panel: `messages_opacity`.
    pub messages: Option<u8>,
    /// What lies on a panel in a colour of its own: `cards_opacity`.
    pub cards: Option<u8>,
}

/// How each part of a window is wanted, once `auto` is settled (TW-12).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Parts {
    /// How opaque the window bar and the status bar are, in percent.
    pub bars: u8,
    /// How opaque the navigator in a dock is, in percent.
    pub navigator: u8,
    /// How opaque every other panel is, in percent.
    pub messages: u8,
    /// How opaque a field, a card, code or a marked row is, in percent.
    pub cards: u8,
    /// How opaque the background's colour is in the gaps between panels, in
    /// percent. Where there are no gaps it means nothing.
    pub gap: u8,
}

/// How opaque menus, dialogs, tooltips and a dock that lies over the centre
/// are to be, and how firmly that is wanted (D1133).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Overlays {
    /// How opaque, in percent: `appearance.window.overlays_opacity`. `None` is
    /// `auto`. More than 100 counts as 100.
    pub opacity: Option<u8>,
    /// Whether the user, a session or a policy set this opacity, and not the
    /// theme or a default. Whose the effect is ([`Wanted`]) says nothing here.
    pub own: bool,
    /// Whether it is wanted in high contrast too, as
    /// `appearance.window.in_high_contrast` says.
    pub in_high_contrast: bool,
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
/// forbids another, and otherwise the nearest effect that the system can
/// draw. A picture behind everything in the window forbids it always, high
/// contrast unless the effect is wanted there too, and the system's setting
/// unless the effect is the user's own. What macOS calls its own, vibrancy
/// and glass, becomes the wallpaper where a system has that, as its windows
/// have it there, and else a blur. A wallpaper may become a blur, and neither
/// a blur nor acrylic a wallpaper. Clear is clear or nothing, and nothing
/// else becomes it.
pub closed spec fn spec_drawn(
    wanted: Wanted,
    high_contrast: bool,
    picture: bool,
    transparency: Transparency,
    can: Can,
) -> Drawn {
    if picture || (high_contrast && !wanted.in_high_contrast) || (transparency is Off
        && !wanted.own) {
        Drawn::Solid
    } else {
        match wanted.effect {
            Effect::Solid => Drawn::Solid,
            Effect::Mica if can.mica => Drawn::Mica,
            Effect::Vibrancy if can.mica => Drawn::Mica,
            Effect::LiquidGlass if can.mica => Drawn::Mica,
            Effect::MicaAlt if can.mica => Drawn::MicaAlt,
            Effect::Mica
            | Effect::MicaAlt
            | Effect::Acrylic
            | Effect::Vibrancy
            | Effect::LiquidGlass
            | Effect::Blur => if can.blur {
                Drawn::Blur
            } else {
                Drawn::Solid
            },
            Effect::Clear => if can.clear {
                Drawn::Clear
            } else {
                Drawn::Solid
            },
        }
    }
}

/// Why a window is not drawn with the effect that is asked for (TW-17).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// It is.
    AsAsked,
    /// A picture lies behind everything in it.
    Picture,
    /// The look is one of high contrast.
    HighContrast,
    /// The system's own transparency is off.
    TransparencyOff,
    /// The system can't draw it. What is drawn is the nearest it can.
    NotHere,
}

/// TW-17. Whether what is drawn is the very effect asked for. What blurs is
/// the system's own way to blur, so each name for it is met by it, but glass,
/// which nothing draws yet.
pub open spec fn spec_is_asked(effect: Effect, drawn: Drawn) -> bool {
    match drawn {
        Drawn::Solid => effect is Solid,
        Drawn::Mica => effect is Mica,
        Drawn::MicaAlt => effect is MicaAlt,
        Drawn::Blur => effect is Acrylic || effect is Vibrancy || effect is Blur,
        Drawn::Clear => effect is Clear,
    }
}

/// TW-12. How each part of a window is wanted. Where nothing shows through
/// the window everything is solid. Otherwise a part takes the value given for
/// it, and without one: the navigator the opacity for all; the other panels
/// the opacity for all over a picture, and else a solid ground; and cards a
/// solid ground. In the gaps the background is bare over a picture, and else
/// as the bars are.
pub closed spec fn spec_parts(wanted: Opacities, picture: bool, through: bool) -> Parts {
    let percent = |value: u8|
        if value > 100 {
            100
        } else {
            value
        };
    let of = |given: Option<u8>, auto: u8|
        if !through {
            100
        } else {
            percent(
                match given {
                    Some(value) => value,
                    None => auto,
                },
            )
        };
    let bars = of(None, wanted.all);
    Parts {
        bars,
        navigator: of(wanted.navigator, wanted.all),
        messages: of(
            wanted.messages,
            if picture {
                wanted.all
            } else {
                100
            },
        ),
        cards: of(wanted.cards, 100),
        gap: if through && picture {
            0
        } else {
            bars
        },
    }
}

/// TW-15. How opaque one panel is wanted: over the centre as what opens over
/// the window is (TW-16), and else as the part it is, the navigator in a dock
/// or any other panel.
pub closed spec fn spec_panel_opacity(
    parts: Parts,
    navigator: bool,
    over_centre: bool,
    overlays: u8,
) -> u8 {
    if over_centre {
        if overlays > 100 {
            100
        } else {
            overlays
        }
    } else if navigator {
        parts.navigator
    } else {
        parts.messages
    }
}

/// TW-16. How opaque menus, dialogs, tooltips and a dock over the centre are
/// wanted: solid without a value, and where high contrast or the system's
/// setting forbids another, as they forbid an effect (TW-1). High contrast
/// does unless the opacity is wanted there too, and the setting unless the
/// opacity is the user's own. Otherwise as is said, up to 100.
pub closed spec fn spec_overlays(
    wanted: Overlays,
    high_contrast: bool,
    transparency: Transparency,
) -> u8 {
    if (high_contrast && !wanted.in_high_contrast) || (transparency is Off && !wanted.own) {
        100
    } else {
        match wanted.opacity {
            Some(value) => if value > 100 {
                100
            } else {
                value
            },
            None => 100,
        }
    }
}

/// TW-1 and TW-16, for the crate: where the system wants no transparency,
/// only a choice of the user's own gets round it.
pub(crate) proof fn lemma_tw1_and_tw16_off_is_solid(
    wanted: Wanted,
    menus: Overlays,
    high_contrast: bool,
    can: Can,
)
    ensures
        spec_drawn(
            Wanted { own: false, ..wanted },
            high_contrast,
            false,
            Transparency::Off,
            can,
        ) is Solid,
        spec_overlays(Overlays { own: false, ..menus }, high_contrast, Transparency::Off) == 100,
{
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

/// TW-13. Whether an ink reads on a ground with a grain of up to `strength`
/// percent on it. What is seen of the ground (TW-3) lies under a speck of any
/// colour at any strength up to that one, which is the same mix once more
/// with the speck on top, and the ink has the contrast on whatever is seen
/// then.
pub closed spec fn spec_reads_grained(
    ink: Rgb,
    ground: Ground,
    strength: int,
    need: Contrast,
) -> bool {
    forall|shade: Rgb, seen: Rgb, speck: Rgb, strong: int, speckled: Rgb|
        spec_can_be_behind(ground.behind, shade) && #[trigger] spec_seen(
            ground.colour,
            spec_percent(ground),
            shade,
            seen,
        ) && 0 <= strong <= strength && #[trigger] spec_seen(speck, strong, seen, speckled)
            ==> spec_contrasts(ink, speckled, need)
}

/// TW-13. Whether every ink reads on a ground with a grain of up to
/// `strength` percent on it.
pub closed spec fn spec_all_read_grained(
    ground: Ground,
    inks: Seq<Rgb>,
    need: Contrast,
    strength: int,
) -> bool {
    forall|i: int|
        0 <= i < inks.len() ==> spec_reads_grained(#[trigger] inks[i], ground, strength, need)
}

/// TW-13. The greatest strength from `strength` down with which every ink
/// reads, and 0 where there is none.
pub closed spec fn spec_grain_from(
    ground: Ground,
    inks: Seq<Rgb>,
    need: Contrast,
    strength: int,
) -> int
    decreases strength,
{
    if strength <= 0 {
        0
    } else if spec_all_read_grained(ground, inks, need, strength) {
        strength
    } else {
        spec_grain_from(ground, inks, need, strength - 1)
    }
}

/// TW-13. The strength of a grain that is wanted at `wanted` percent.
pub closed spec fn spec_grain(ground: Ground, inks: Seq<Rgb>, need: Contrast, wanted: int) -> int {
    spec_grain_from(
        ground,
        inks,
        need,
        if wanted > 100 {
            100
        } else {
            wanted
        },
    )
}

/// TW-13, a second time: whether a speck of just this strength hides some
/// ink: there are a shade behind the ground, a colour of the speck and a
/// rounding of either mix that do.
pub open spec fn spec_speck_hides(
    ground: Ground,
    inks: Seq<Rgb>,
    need: Contrast,
    strength: int,
) -> bool {
    exists|i: int, shade: Rgb, seen: Rgb, speck: Rgb, speckled: Rgb|
        0 <= i < inks.len() && spec_can_be_behind(ground.behind, shade) && #[trigger] spec_shows(
            ground.colour,
            spec_percent(ground),
            shade,
            seen,
        ) && #[trigger] spec_shows(speck, strength, seen, speckled) && !spec_contrasts(
            #[trigger] inks[i],
            speckled,
            need,
        )
}

/// TW-14. The strength of a grain, at most 100 percent.
pub open spec fn spec_strength(grain: u8) -> int {
    if grain <= 100 {
        grain as int
    } else {
        100
    }
}

/// TW-14. The shades seen on a ground with a grain of up to `strength` percent
/// on it: from black at that strength over the darkest that is seen of the
/// ground, rounded down, to white over the lightest, rounded up.
pub closed spec fn spec_seen_on(ground: Ground, strength: int) -> Behind {
    let bare = Behind {
        darkest: spec_darkest(ground.colour, spec_percent(ground), ground.behind),
        lightest: spec_lightest(ground.colour, spec_percent(ground), ground.behind),
    };
    Behind {
        darkest: spec_darkest(Rgb { red: 0, green: 0, blue: 0 }, strength, bare),
        lightest: spec_lightest(Rgb { red: 255, green: 255, blue: 255 }, strength, bare),
    }
}

/// TW-14, a second time: whether a colour can be seen on a ground with a grain
/// of up to `strength` percent on it: there are a shade behind the ground, a
/// speck, its strength and a rounding of either mix that show it.
pub open spec fn spec_can_be_seen(ground: Ground, strength: int, colour: Rgb) -> bool {
    exists|shade: Rgb, seen: Rgb, speck: Rgb, strong: int|
        spec_can_be_behind(ground.behind, shade) && #[trigger] spec_shows(
            ground.colour,
            spec_percent(ground),
            shade,
            seen,
        ) && 0 <= strong <= strength && #[trigger] spec_shows(speck, strong, seen, colour)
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

/// A percentage, of which more than 100 count as 100.
fn at_most_100(percent: u8) -> (r: u8)
    ensures
        percent <= 100 ==> r == percent,
        percent > 100 ==> r == 100,
{
    if percent <= 100 {
        percent
    } else {
        100
    }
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
        let percent = at_most_100(ground.cover);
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

/// Decides what a window is drawn with. `wanted` is the effect that the theme
/// or the user asks for, whether it is the user's own, and whether it is
/// wanted in high contrast too; `high_contrast` whether the colour scheme in
/// use is one of high contrast, `picture` whether a picture is drawn behind
/// everything in the window, `transparency` what the operating system says of
/// its own setting, and `can` what its windows can be drawn with.
///
/// A picture is drawn only once its shades are known. One that is still
/// being decoded, or could not be, is no `picture` here (D1004).
///
/// - TW-1: solid where solid is wanted, with a picture, which hides what is
///   behind the window, in high contrast unless the effect is wanted there
///   too, and where the system's transparency is off unless the effect is the
///   user's own. Otherwise a wallpaper where the system has it, for vibrancy
///   and glass too, else a blur where it has that, else solid; for acrylic
///   or a blur a blur where it has that, else solid; and for clear what is behind as it is where it can
///   show that, else solid.
/// - TW-2: so what is drawn is always something the system can draw, a
///   setting that is unknown forbids nothing, and nothing but clear is drawn
///   clear.
/// - TW-8: the function has no precondition and never panics.
pub fn window_effect(
    wanted: Wanted,
    high_contrast: bool,
    picture: bool,
    transparency: Transparency,
    can: Can,
) -> (r: Drawn)
    ensures
        r == spec_drawn(wanted, high_contrast, picture, transparency, can),
        // TW-1 and TW-2, a second time, by what is drawn.
        r is Mica <==> (wanted.effect is Mica || wanted.effect is Vibrancy
            || wanted.effect is LiquidGlass) && can.mica && !picture && (!high_contrast
            || wanted.in_high_contrast) && (!(transparency is Off) || wanted.own),
        r is MicaAlt <==> wanted.effect is MicaAlt && can.mica && !picture && (!high_contrast
            || wanted.in_high_contrast) && (!(transparency is Off) || wanted.own),
        r is Blur <==> can.blur && !picture && (!high_contrast || wanted.in_high_contrast) && (!(
        transparency is Off) || wanted.own) && (wanted.effect is Blur || wanted.effect is Acrylic
            || (!can.mica && (wanted.effect is Mica || wanted.effect is MicaAlt
            || wanted.effect is Vibrancy || wanted.effect is LiquidGlass))),
        r is Clear <==> wanted.effect is Clear && can.clear && !picture && (!high_contrast
            || wanted.in_high_contrast) && (!(transparency is Off) || wanted.own),
        // TW-2. What forbids it.
        wanted.effect is Solid ==> r is Solid,
        picture ==> r is Solid,
        high_contrast && !wanted.in_high_contrast ==> r is Solid,
        transparency is Off && !wanted.own ==> r is Solid,
        // TW-2. Only what the system can draw.
        !can.mica && !can.blur && !can.clear ==> r is Solid,
{
    let hidden = high_contrast && !wanted.in_high_contrast;
    let off = matches!(transparency, Transparency::Off) && !wanted.own;
    if picture || hidden || off {
        return Drawn::Solid;
    }
    match wanted.effect {
        Effect::Solid => Drawn::Solid,
        Effect::Clear => {
            if can.clear {
                Drawn::Clear
            } else {
                Drawn::Solid
            }
        },
        Effect::Mica | Effect::Vibrancy | Effect::LiquidGlass => {
            if can.mica {
                Drawn::Mica
            } else if can.blur {
                Drawn::Blur
            } else {
                Drawn::Solid
            }
        },
        Effect::MicaAlt => {
            if can.mica {
                Drawn::MicaAlt
            } else if can.blur {
                Drawn::Blur
            } else {
                Drawn::Solid
            }
        },
        Effect::Acrylic | Effect::Blur => {
            if can.blur {
                Drawn::Blur
            } else {
                Drawn::Solid
            }
        },
    }
}

/// Says why `window_effect` doesn't answer the effect that is asked for. Of
/// several reasons it is the first here: a picture, high contrast, the
/// system's setting, and what the system can draw.
///
/// - TW-17: it is as asked exactly where what is drawn is what was asked for
///   ([`spec_is_asked`]). A reason that forbids every effect is named only
///   where it holds, and that the system can't draw one only where nothing
///   forbids it.
pub fn why_drawn(
    wanted: Wanted,
    high_contrast: bool,
    picture: bool,
    transparency: Transparency,
    can: Can,
) -> (r: Why)
    ensures
        r is AsAsked <==> spec_is_asked(
            wanted.effect,
            spec_drawn(wanted, high_contrast, picture, transparency, can),
        ),
        r is Picture <==> !(wanted.effect is Solid) && picture,
        r is HighContrast <==> !(wanted.effect is Solid) && !picture && high_contrast
            && !wanted.in_high_contrast,
        r is TransparencyOff <==> !(wanted.effect is Solid) && !picture && (!high_contrast
            || wanted.in_high_contrast) && transparency is Off && !wanted.own,
{
    if matches!(wanted.effect, Effect::Solid) {
        return Why::AsAsked;
    }
    if picture {
        return Why::Picture;
    }
    if high_contrast && !wanted.in_high_contrast {
        return Why::HighContrast;
    }
    if matches!(transparency, Transparency::Off) && !wanted.own {
        return Why::TransparencyOff;
    }
    let there = match wanted.effect {
        Effect::Solid => true,
        Effect::Mica | Effect::MicaAlt => can.mica,
        Effect::Acrylic | Effect::Blur => can.blur,
        // A system with the wallpaper draws that for it.
        Effect::Vibrancy => can.blur && !can.mica,
        Effect::LiquidGlass => false,
        Effect::Clear => can.clear,
    };
    if there {
        Why::AsAsked
    } else {
        Why::NotHere
    }
}

/// Settles how opaque each part of a window is wanted. `wanted` is what the
/// settings say, `picture` whether a picture is drawn behind everything in the
/// window, and `through` whether anything shows through the window at all: an
/// effect that is not solid ([`window_effect`]), or the picture.
///
/// These are the opacities that are wanted. [`cover`] raises one where what
/// is written on the part could not be read.
///
/// - TW-12: all of it is solid where nothing shows through. Otherwise a value
///   that is given is taken as it is, and more than 100 as 100. The bars have
///   the opacity for all. Without a value of its own the navigator has the
///   opacity for all too, whether there are gaps between the panels or not;
///   the other panels have it over a picture, and are solid over the desktop;
///   and cards are solid.
/// - TW-12, the gaps between panels: over a picture the background is not
///   drawn there, and else it is as the bars are, however opaque the panels
///   are. Where there are no gaps the answer means nothing, and the caller
///   draws none.
/// - TW-8: the function has no precondition and never panics.
pub fn parts(wanted: Opacities, picture: bool, through: bool) -> (r: Parts)
    ensures
        r == spec_parts(wanted, picture, through),
        // TW-12, a second time, part by part. Nothing shows through.
        !through ==> r.bars == 100 && r.navigator == 100 && r.messages == 100 && r.cards == 100,
        // What is given is taken, up to 100.
        through ==> r.bars == wanted.all || (wanted.all > 100 && r.bars == 100),
        through ==> (wanted.navigator matches Some(given) ==> r.navigator == given || (given > 100
            && r.navigator == 100)),
        through ==> (wanted.messages matches Some(given) ==> r.messages == given || (given > 100
            && r.messages == 100)),
        through ==> (wanted.cards matches Some(given) ==> r.cards == given || (given > 100
            && r.cards == 100)),
        r.bars <= 100 && r.navigator <= 100 && r.messages <= 100 && r.cards <= 100,
        // `auto`: as the bars, or solid.
        wanted.navigator is None ==> r.navigator == r.bars,
        wanted.messages is None && picture ==> r.messages == r.bars,
        wanted.messages is None && !picture ==> r.messages == 100,
        wanted.cards is None ==> r.cards == 100,
        // The gaps, by what is answered.
        r.gap <= 100,
        !through ==> r.gap == 100,
        through && picture ==> r.gap == 0,
        !picture ==> r.gap == r.bars,
{
    if !through {
        return Parts { bars: 100, navigator: 100, messages: 100, cards: 100, gap: 100 };
    }
    let bars = at_most_100(wanted.all);
    Parts {
        bars,
        navigator: given_or(wanted.navigator, bars),
        messages: given_or(
            wanted.messages,
            if picture {
                bars
            } else {
                100
            },
        ),
        cards: given_or(wanted.cards, 100),
        gap: if picture {
            0
        } else {
            bars
        },
    }
}

/// `given`, and more than 100 as 100, or `auto` where nothing is given.
fn given_or(given: Option<u8>, auto: u8) -> (percent: u8)
    ensures
        percent == match given {
            Some(value) => if value > 100 {
                100
            } else {
                value
            },
            None => auto,
        },
{
    match given {
        Some(value) => at_most_100(value),
        None => auto,
    }
}

/// Says how opaque one panel is wanted, in percent. `parts` is what the
/// function [`parts`] answered, `navigator` whether the panel is the navigator
/// in a dock, `over_centre` whether it is in a dock that lies over the
/// centre, and `overlays` what the function [`overlays`] answered. The
/// navigator in the centre is a panel like the others.
///
/// - TW-15: a panel over the centre is as opaque as menus and dialogs are,
///   whatever is wanted of the parts, and so solid unless somebody asked for
///   less. More than 100 counts as 100. Beside the centre, and in it, the
///   navigator in a dock is as the navigator is wanted and any other panel as
///   the messages are.
/// - TW-8: the function has no precondition and never panics.
pub fn panel_opacity(parts: Parts, navigator: bool, over_centre: bool, overlays: u8) -> (r: u8)
    ensures
        r == spec_panel_opacity(parts, navigator, over_centre, overlays),
        // TW-15, a second time, case by case.
        over_centre && overlays <= 100 ==> r == overlays,
        over_centre && overlays > 100 ==> r == 100,
        !over_centre && navigator ==> r == parts.navigator,
        !over_centre && !navigator ==> r == parts.messages,
{
    if over_centre {
        at_most_100(overlays)
    } else if navigator {
        parts.navigator
    } else {
        parts.messages
    }
}

/// Settles how opaque menus, dialogs, tooltips and a dock that lies over the
/// centre are wanted, in percent. `wanted` is what the settings say of them,
/// `high_contrast` whether the colour scheme in use is one of high contrast,
/// and `transparency` what the operating system says of its own setting.
///
/// What lies behind them is Kyubi itself, so neither what the window is drawn
/// with nor a picture behind it is asked about. This is the opacity that is
/// wanted. [`cover`] raises it where what is written there could not be read.
///
/// - TW-16: solid without a value, in high contrast unless the opacity is
///   wanted there too, and where the system's transparency is off unless the
///   opacity is the user's own. A setting that is unknown forbids nothing.
///   Otherwise the value that is given, and more than 100 as 100.
/// - TW-8: the function has no precondition and never panics.
pub fn overlays(wanted: Overlays, high_contrast: bool, transparency: Transparency) -> (r: u8)
    ensures
        r == spec_overlays(wanted, high_contrast, transparency),
        // TW-16, a second time, case by case. What makes them solid.
        r <= 100,
        wanted.opacity is None ==> r == 100,
        high_contrast && !wanted.in_high_contrast ==> r == 100,
        transparency is Off && !wanted.own ==> r == 100,
        // Where nothing does, what is given is taken, up to 100.
        (!high_contrast || wanted.in_high_contrast) && (transparency is On
            || transparency is Unknown || wanted.own) ==> (wanted.opacity matches Some(given) ==> r
            == given || (given > 100 && r == 100)),
{
    let hidden = high_contrast && !wanted.in_high_contrast;
    let off = matches!(transparency, Transparency::Off) && !wanted.own;
    if hidden || off {
        100
    } else {
        given_or(wanted.opacity, 100)
    }
}

/// Finds how opaque a colour has to be, in percent, where it is laid over
/// something that Kyubi does not control: the desktop behind the window, a
/// picture or a grain. `ground` is that colour, `inks` the colours of what
/// is written and drawn on it, `need` the contrast that each of them has to
/// have, `wanted` how opaque the theme or the user wants it, and `behind`
/// the shades that can lie under it: those of the picture, those that
/// [`seen`] answers for the panel under a card or a marked row, or
/// [`ANYTHING`].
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

/// Finds how strong a grain may be, in percent, that lies on a ground under
/// what is written there. `ground` is that ground at the cover it is painted
/// with, and what can lie behind it; `inks`, `need` as for [`cover`]; and
/// `wanted` how strong the theme or the user wants the grain. Each speck of
/// it is black, white or a colour between, at any strength from 0 to the
/// answer.
///
/// - TW-13: two mixes are seen, each as TW-3 has it: first the ground at its
///   cover over what is behind, and on that the speck at its strength. The
///   answer is the greatest strength, up to `wanted` and up to 100, with
///   which every ink has the contrast on every colour that can be seen after
///   both. It is 0 where even a grain of one percent hides an ink, and where
///   an ink cannot be read without a grain. Without an ink it is `wanted`.
/// - A speck of any colour counts, and not only black and white, since the
///   specks of a grain differ in strength: what can be seen is every colour
///   from the darkest to the lightest (TW-4).
/// - A cover of more than 100 counts as 100. On a solid ground the answer is
///   100 less the cover that TW-5 gives the ground over anything when 100 less
///   the grain wanted is the cover wanted.
/// - TW-8: the function has no precondition and never panics.
pub fn grain(ground: Ground, inks: &[Rgb], need: Contrast, wanted: u8) -> (r: u8)
    ensures
        r as int == spec_grain(ground, inks@, need, wanted as int),
        // TW-13. Never stronger than wanted, and never more than 100.
        r <= wanted,
        r <= 100,
        // TW-13, a second time, in numbers: whichever shade is behind,
        // whatever the speck, and however each mix is rounded, every ink has
        // the contrast on what is seen, if it has it without a grain.
        r > 0 || !spec_hides(ground.colour, inks@, need, spec_percent(ground), ground.behind)
            ==> forall|i: int, shade: Rgb, seen: Rgb, speck: Rgb, strong: int, speckled: Rgb|
            0 <= i < inks@.len() && spec_can_be_behind(ground.behind, shade)
                && #[trigger] spec_shows(ground.colour, spec_percent(ground), shade, seen) && 0
                <= strong <= r && #[trigger] spec_shows(speck, strong, seen, speckled)
                ==> spec_contrasts(#[trigger] inks@[i], speckled, need),
        // TW-13, a second time: at any greater strength, up to the one
        // wanted, some speck of that very strength hides an ink.
        forall|more: int|
            r < more <= wanted && more <= 100 ==> #[trigger] spec_speck_hides(
                ground,
                inks@,
                need,
                more,
            ),
        // TW-13. An ink that cannot be read without a grain.
        spec_hides(ground.colour, inks@, need, spec_percent(ground), ground.behind) ==> r == 0,
        // TW-13. No ink.
        inks@.len() == 0 ==> r == wanted || (wanted > 100 && r == 100),
        // TW-13 with TW-5. On a solid ground the grain takes what the ground
        // would leave to anything behind it.
        ground.cover >= 100 && wanted <= 100 ==> r == 100 - spec_cover(
            ground.colour,
            inks@,
            need,
            100 - wanted,
            ANYTHING,
        ),
{
    let most = at_most_100(wanted);
    let mut strength = most;
    proof {
        lemma_what_a_grain_does(ground, inks@, need, most as int);
        if ground.cover >= 100 {
            lemma_a_grain_takes_the_rest(ground, inks@, need, most as int);
        }
    }
    // An ink reads with a grain when it reads over the shades seen with that
    // grain under a cover of 0, whose colour then means nothing (TW-14).
    while strength > 0 && !all_read(ground.colour, inks, need, 0, seen(ground, strength))
        invariant
            strength <= most <= 100,
            spec_grain_from(ground, inks@, need, most as int) == spec_grain_from(
                ground,
                inks@,
                need,
                strength as int,
            ),
        decreases strength,
    {
        proof {
            lemma_all_read_among_the_shades(ground, inks@, need, strength as int);
        }
        strength -= 1;
    }
    proof {
        if strength > 0 {
            lemma_all_read_among_the_shades(ground, inks@, need, strength as int);
        }
    }
    strength
}

/// Finds what can be seen of a ground with a grain on it, as the shades that
/// are behind whatever is drawn on top. `ground` is that ground at the cover
/// it is painted with, and what can lie behind it, and `grain` how strong the
/// grain on it is, in percent, and 0 where there is none.
///
/// The answer is `behind` for what comes next: for [`cover`] with a card or a
/// marked row, which lies on the panel, and for [`readable_through`] with a
/// security mark or the system's accent colour, in a [`Ground`] whose cover
/// is 0 and whose colour then means nothing.
///
/// - TW-14: a colour is among the shades answered exactly when it can be seen,
///   after the ground's mix over what is behind it and the mix of a speck, of
///   any colour and at any strength up to `grain`, over that (TW-13). So an
///   ink reads on the ground with its grain exactly when it reads over these
///   shades with nothing between.
/// - The darkest is never above the lightest, and both can be seen.
/// - A grain of more than 100 counts as 100, as a cover does. Then anything
///   can be seen; a solid ground without a grain is itself.
/// - TW-8: the function has no precondition and never panics.
pub fn seen(ground: Ground, grain: u8) -> (r: Behind)
    ensures
        r == spec_seen_on(ground, spec_strength(grain)),
        // TW-14. What reads on the ground with its grain, reads over the
        // answer with a cover of 0, whatever the colour of that cover.
        forall|ink: Rgb, need: Contrast, any: Rgb| #[trigger]
            spec_reads_over(ink, any, 0, need, r) <==> spec_reads_grained(
                ink,
                ground,
                spec_strength(grain),
                need,
            ),
        // TW-14, a second time, in numbers: the shades are all that can be
        // seen, and nothing else.
        forall|colour: Rgb|
            #![trigger spec_can_be_behind(r, colour)]
            #![trigger spec_can_be_seen(ground, spec_strength(grain), colour)]
            spec_can_be_behind(r, colour) <==> spec_can_be_seen(
                ground,
                spec_strength(grain),
                colour,
            ),
        // TW-14. Both ends can be seen themselves, and are in order.
        spec_can_be_seen(ground, spec_strength(grain), r.darkest),
        spec_can_be_seen(ground, spec_strength(grain), r.lightest),
        r.darkest.red <= r.lightest.red && r.darkest.green <= r.lightest.green && r.darkest.blue
            <= r.lightest.blue,
        // TW-14. A solid ground without a grain, and nothing but grain.
        ground.cover >= 100 && grain == 0 ==> r.darkest == ground.colour && r.lightest
            == ground.colour,
        grain >= 100 ==> r == ANYTHING,
{
    let percent = at_most_100(ground.cover);
    let strength = at_most_100(grain);
    let bare = Behind {
        darkest: darkest(ground.colour, percent, ground.behind),
        lightest: lightest(ground.colour, percent, ground.behind),
    };
    proof {
        lemma_what_a_grain_shows(ground, strength as int);
    }
    Behind {
        darkest: darkest(ANYTHING.darkest, strength, bare),
        lightest: lightest(ANYTHING.lightest, strength, bare),
    }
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

/// TW-13. A speck lies on what is seen as that would lie on the speck, with
/// the shares changed.
proof fn lemma_shares_changed(speck: u8, strength: int, under: u8, seen: u8)
    ensures
        spec_seen_channel(speck, strength, under, seen) <==> spec_seen_channel(
            under,
            100 - strength,
            speck,
            seen,
        ),
{
    assert(100 - (100 - strength) == strength);
}

/// TW-14. A channel can be seen as every value between black over the least
/// and white over the greatest, already at this one strength, and `r` is what
/// to lay the speck over, a value from the least to the greatest, and the
/// speck.
proof fn lemma_speck_reached(least: u8, greatest: u8, strength: int, seen: u8) -> (r: (u8, u8))
    requires
        0 <= strength <= 100,
        least <= greatest,
        ((100 - strength) * least) / 100 <= seen <= (strength * 255 + (100 - strength) * greatest
            + 99) / 100,
    ensures
        least <= r.0 <= greatest,
        spec_seen_channel(r.1, strength, r.0, seen),
{
    if seen <= (strength * 255 + (100 - strength) * least + 99) / 100 {
        assert(100 - (100 - strength) == strength);
        let speck = lemma_channel_reached(least, 100 - strength, seen, 0, 255);
        lemma_shares_changed(speck, strength, least, seen);
        (least, speck)
    } else {
        let under = lemma_channel_reached(255, strength, seen, least, greatest);
        (under, 255)
    }
}

/// TW-14. A speck of any colour, at this strength or a weaker one, shows a
/// channel no darker than black over the least and no lighter than white over
/// the greatest.
proof fn lemma_no_speck_reaches_further(
    least: u8,
    under: u8,
    greatest: u8,
    speck: u8,
    strong: int,
    strength: int,
    seen: u8,
)
    requires
        0 <= strong <= strength <= 100,
        least <= under <= greatest,
        spec_seen_channel(speck, strong, under, seen),
    ensures
        ((100 - strength) * least) / 100 <= seen <= (strength * 255 + (100 - strength) * greatest
            + 99) / 100,
{
    assert((100 - strength) * least <= strong * speck + (100 - strong) * under) by (nonlinear_arith)
        requires
            0 <= strong <= strength <= 100,
            0 <= least <= under,
            0 <= speck,
    ;
    assert(strong * speck + (100 - strong) * under <= strength * 255 + (100 - strength) * greatest)
        by (nonlinear_arith)
        requires
            0 <= strong <= strength <= 100,
            under <= greatest <= 255,
            speck <= 255,
    ;
}

/// TW-14. The two ends of what is seen with a grain, by the channels of the
/// two ends without one, and that they are in order.
proof fn lemma_the_ends_with_a_grain(ground: Ground, strength: int)
    requires
        0 <= strength <= 100,
    ensures
        ({
            let least = spec_darkest(ground.colour, spec_percent(ground), ground.behind);
            let greatest = spec_lightest(ground.colour, spec_percent(ground), ground.behind);
            let ends = spec_seen_on(ground, strength);
            let dark = |c: u8| ((100 - strength) * c) / 100;
            let light = |c: u8| (strength * 255 + (100 - strength) * c + 99) / 100;
            &&& spec_within(least, least, greatest)
            &&& ends.darkest.red == dark(least.red)
            &&& ends.darkest.green == dark(least.green)
            &&& ends.darkest.blue == dark(least.blue)
            &&& ends.lightest.red == light(greatest.red)
            &&& ends.lightest.green == light(greatest.green)
            &&& ends.lightest.blue == light(greatest.blue)
            &&& spec_within(ends.darkest, ends.darkest, ends.lightest)
        }),
{
    let least = spec_darkest(ground.colour, spec_percent(ground), ground.behind);
    let greatest = spec_lightest(ground.colour, spec_percent(ground), ground.behind);
    lemma_the_ends_are_in_order(ground.colour, spec_percent(ground), ground.behind);
    assert(strength * 0 == 0);
    lemma_between_the_ends(0, strength, least.red, least.red, greatest.red);
    lemma_between_the_ends(0, strength, least.green, least.green, greatest.green);
    lemma_between_the_ends(0, strength, least.blue, least.blue, greatest.blue);
    lemma_between_the_ends(255, strength, least.red, least.red, greatest.red);
    lemma_between_the_ends(255, strength, least.green, least.green, greatest.green);
    lemma_between_the_ends(255, strength, least.blue, least.blue, greatest.blue);
}

/// TW-14. A colour between the two ends is seen at this very strength, and
/// `r` is the shade behind the ground, what is seen of the ground then, and
/// the speck.
proof fn lemma_shown_with_a_grain(ground: Ground, strength: int, colour: Rgb) -> (r: (
    Rgb,
    Rgb,
    Rgb,
))
    requires
        0 <= strength <= 100,
        spec_can_be_behind(spec_seen_on(ground, strength), colour),
    ensures
        spec_can_be_behind(ground.behind, r.0),
        spec_seen(ground.colour, spec_percent(ground), r.0, r.1),
        spec_seen(r.2, strength, r.1, colour),
{
    let percent = spec_percent(ground);
    let least = spec_darkest(ground.colour, percent, ground.behind);
    let greatest = spec_lightest(ground.colour, percent, ground.behind);
    lemma_the_ends_with_a_grain(ground, strength);
    let red = lemma_speck_reached(least.red, greatest.red, strength, colour.red);
    let green = lemma_speck_reached(least.green, greatest.green, strength, colour.green);
    let blue = lemma_speck_reached(least.blue, greatest.blue, strength, colour.blue);
    let seen = Rgb { red: red.0, green: green.0, blue: blue.0 };
    let speck = Rgb { red: red.1, green: green.1, blue: blue.1 };
    lemma_what_can_be_seen(ground.colour, percent, seen, ground.behind);
    let shade = choose|shade: Rgb|
        spec_can_be_behind(ground.behind, shade) && #[trigger] spec_seen(
            ground.colour,
            percent,
            shade,
            seen,
        );
    (shade, seen, speck)
}

/// TW-14. What is seen after both mixes lies between the two ends.
proof fn lemma_shown_is_among_the_shades(
    ground: Ground,
    strength: int,
    shade: Rgb,
    seen: Rgb,
    speck: Rgb,
    strong: int,
    colour: Rgb,
)
    requires
        0 <= strong <= strength <= 100,
        spec_can_be_behind(ground.behind, shade),
        spec_seen(ground.colour, spec_percent(ground), shade, seen),
        spec_seen(speck, strong, seen, colour),
    ensures
        spec_can_be_behind(spec_seen_on(ground, strength), colour),
{
    let least = spec_darkest(ground.colour, spec_percent(ground), ground.behind);
    let greatest = spec_lightest(ground.colour, spec_percent(ground), ground.behind);
    lemma_the_ends_with_a_grain(ground, strength);
    lemma_what_can_be_seen(ground.colour, spec_percent(ground), seen, ground.behind);
    lemma_no_speck_reaches_further(
        least.red,
        seen.red,
        greatest.red,
        speck.red,
        strong,
        strength,
        colour.red,
    );
    lemma_no_speck_reaches_further(
        least.green,
        seen.green,
        greatest.green,
        speck.green,
        strong,
        strength,
        colour.green,
    );
    lemma_no_speck_reaches_further(
        least.blue,
        seen.blue,
        greatest.blue,
        speck.blue,
        strong,
        strength,
        colour.blue,
    );
}

/// TW-14. An ink reads with a grain exactly when it reads over the shades
/// seen with that grain, with nothing between.
proof fn lemma_read_among_the_shades(
    ink: Rgb,
    ground: Ground,
    strength: int,
    need: Contrast,
    any: Rgb,
)
    requires
        0 <= strength <= 100,
    ensures
        spec_reads_over(ink, any, 0, need, spec_seen_on(ground, strength)) <==> spec_reads_grained(
            ink,
            ground,
            strength,
            need,
        ),
{
    let shades = spec_seen_on(ground, strength);
    if spec_reads_over(ink, any, 0, need, shades) {
        assert forall|shade: Rgb, seen: Rgb, speck: Rgb, strong: int, speckled: Rgb|
            spec_can_be_behind(ground.behind, shade) && #[trigger] spec_seen(
                ground.colour,
                spec_percent(ground),
                shade,
                seen,
            ) && 0 <= strong <= strength && #[trigger] spec_seen(
                speck,
                strong,
                seen,
                speckled,
            ) implies spec_contrasts(ink, speckled, need) by {
            lemma_shown_is_among_the_shades(ground, strength, shade, seen, speck, strong, speckled);
            assert(spec_seen(any, 0, speckled, speckled));
        }
    }
    if spec_reads_grained(ink, ground, strength, need) {
        assert forall|shade: Rgb, seen: Rgb|
            spec_can_be_behind(shades, shade) && #[trigger] spec_seen(
                any,
                0,
                shade,
                seen,
            ) implies spec_contrasts(ink, seen, need) by {
            assert(seen == shade);
            let shown = lemma_shown_with_a_grain(ground, strength, shade);
        }
    }
}

/// TW-14. The same of every ink there is.
proof fn lemma_all_read_among_the_shades(
    ground: Ground,
    inks: Seq<Rgb>,
    need: Contrast,
    strength: int,
)
    requires
        0 <= strength <= 100,
    ensures
        spec_all_read(ground.colour, inks, need, 0, spec_seen_on(ground, strength))
            <==> spec_all_read_grained(ground, inks, need, strength),
{
    let shades = spec_seen_on(ground, strength);
    assert forall|i: int| 0 <= i < inks.len() implies (spec_reads_over(
        #[trigger] inks[i],
        ground.colour,
        0,
        need,
        shades,
    ) <==> spec_reads_grained(inks[i], ground, strength, need)) by {
        lemma_read_among_the_shades(inks[i], ground, strength, need, ground.colour);
    }
}

/// TW-3. Of a solid ground both ends are its own colour.
proof fn lemma_solid_ends(ground: Ground)
    requires
        ground.cover >= 100,
    ensures
        spec_darkest(ground.colour, spec_percent(ground), ground.behind) == ground.colour,
        spec_lightest(ground.colour, spec_percent(ground), ground.behind) == ground.colour,
{
    assert(spec_percent(ground) == 100);
}

/// TW-3. With a cover of 0 the two ends of what is seen are those of the
/// shades behind, whatever the colour of that cover.
proof fn lemma_nothing_between(any: Rgb, shades: Behind)
    requires
        spec_within(shades.darkest, shades.darkest, shades.lightest),
    ensures
        spec_darkest(any, 0, shades) == shades.darkest,
        spec_lightest(any, 0, shades) == shades.lightest,
{
}

/// TW-14. What `seen` answers, in the words of its contract.
proof fn lemma_what_a_grain_shows(ground: Ground, strength: int)
    requires
        0 <= strength <= 100,
    ensures
        ({
            let r = spec_seen_on(ground, strength);
            &&& forall|ink: Rgb, need: Contrast, any: Rgb| #[trigger]
                spec_reads_over(ink, any, 0, need, r) <==> spec_reads_grained(
                    ink,
                    ground,
                    strength,
                    need,
                )
            &&& forall|colour: Rgb|
                #![trigger spec_can_be_behind(r, colour)]
                #![trigger spec_can_be_seen(ground, strength, colour)]
                spec_can_be_behind(r, colour) <==> spec_can_be_seen(ground, strength, colour)
            &&& spec_can_be_behind(r, r.darkest) && spec_can_be_behind(r, r.lightest)
            &&& r.darkest.red <= r.lightest.red && r.darkest.green <= r.lightest.green
                && r.darkest.blue <= r.lightest.blue
            &&& ground.cover >= 100 && strength == 0 ==> r.darkest == ground.colour && r.lightest
                == ground.colour
            &&& strength == 100 ==> r == ANYTHING
        }),
{
    let shades = spec_seen_on(ground, strength);
    lemma_seen_is_shown();
    lemma_the_ends_with_a_grain(ground, strength);
    if ground.cover >= 100 {
        lemma_solid_ends(ground);
    }
    if strength == 100 {
        assert forall|c: u8| #[trigger] ((100 - strength) * c) == 0 by {
            assert((100 - strength) * c == 0) by (nonlinear_arith)
                requires
                    strength == 100,
            ;
        }
        assert(strength * 255 == 25_500);
        assert(shades.darkest.red == 0 && shades.lightest.red == 255);
        assert(shades.darkest.green == 0 && shades.lightest.green == 255);
        assert(shades.darkest.blue == 0 && shades.lightest.blue == 255);
        assert(shades.darkest == ANYTHING.darkest);
        assert(shades.lightest == ANYTHING.lightest);
    }
    assert forall|ink: Rgb, need: Contrast, any: Rgb| #[trigger]
        spec_reads_over(ink, any, 0, need, shades) <==> spec_reads_grained(
            ink,
            ground,
            strength,
            need,
        ) by {
        lemma_read_among_the_shades(ink, ground, strength, need, any);
    }
    assert forall|colour: Rgb|
        #![trigger spec_can_be_behind(shades, colour)]
        #![trigger spec_can_be_seen(ground, strength, colour)]
        spec_can_be_behind(shades, colour) <==> spec_can_be_seen(ground, strength, colour) by {
        if spec_can_be_behind(shades, colour) {
            let shown = lemma_shown_with_a_grain(ground, strength, colour);
            assert(spec_shows(ground.colour, spec_percent(ground), shown.0, shown.1));
            assert(spec_shows(shown.2, strength, shown.1, colour));
        }
        if spec_can_be_seen(ground, strength, colour) {
            let (shade, seen, speck, strong) = choose|
                shade: Rgb,
                seen: Rgb,
                speck: Rgb,
                strong: int,
            |
                spec_can_be_behind(ground.behind, shade) && #[trigger] spec_shows(
                    ground.colour,
                    spec_percent(ground),
                    shade,
                    seen,
                ) && 0 <= strong <= strength && #[trigger] spec_shows(speck, strong, seen, colour);
            lemma_shown_is_among_the_shades(ground, strength, shade, seen, speck, strong, colour);
        }
    }
}

/// TW-14, in values: what is seen of the surface of Kyubi's own dark theme.
proof fn lemma_shades_on_the_dark_surface()
    ensures
        ({
            let grey = |v: u8| Rgb { red: v, green: v, blue: v };
            let rgb = |red: u8, green: u8, blue: u8| Rgb { red, green, blue };
            let picture = Behind { darkest: grey(0x10), lightest: grey(0x80) };
            let on = |cover: u8, behind: Behind, strength: int|
                spec_seen_on(Ground { colour: rgb(0x17, 0x1b, 0x1d), cover, behind }, strength);
            let shades = |darkest: Rgb, lightest: Rgb| Behind { darkest, lightest };
            &&& on(85, ANYTHING, 0) == shades(rgb(0x13, 0x16, 0x18), rgb(0x3a, 0x3e, 0x3f))
            &&& on(80, ANYTHING, 10) == shades(rgb(0x10, 0x12, 0x14), rgb(0x59, 0x5c, 0x5d))
            &&& on(72, ANYTHING, 0) == shades(rgb(0x10, 0x13, 0x14), rgb(0x58, 0x5b, 0x5d))
            &&& on(100, ANYTHING, 20) == on(80, ANYTHING, 0)
            &&& on(60, ANYTHING, 0) == shades(rgb(0x0d, 0x10, 0x11), rgb(0x74, 0x77, 0x78))
            &&& on(60, ANYTHING, 10) == shades(rgb(0x0b, 0x0e, 0x0f), rgb(0x82, 0x85, 0x86))
            &&& on(60, picture, 10) == shades(rgb(0x12, 0x13, 0x14), rgb(0x54, 0x57, 0x58))
            &&& on(0, picture, 0) == picture
            &&& on(255, picture, 0) == on(100, ANYTHING, 0)
        }),
{
    assert(spec_shown(spec_rgb(0x17, 0x1b, 0x1d), 85, ANYTHING, 0) == Behind {
        darkest: spec_rgb(0x13, 0x16, 0x18),
        lightest: spec_rgb(0x3a, 0x3e, 0x3f),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0x17, 0x1b, 0x1d), 80, ANYTHING, 10) == Behind {
        darkest: spec_rgb(0x10, 0x12, 0x14),
        lightest: spec_rgb(0x59, 0x5c, 0x5d),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0x17, 0x1b, 0x1d), 72, ANYTHING, 0) == Behind {
        darkest: spec_rgb(0x10, 0x13, 0x14),
        lightest: spec_rgb(0x58, 0x5b, 0x5d),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0x17, 0x1b, 0x1d), 100, ANYTHING, 20) == Behind {
        darkest: spec_rgb(0x12, 0x15, 0x17),
        lightest: spec_rgb(0x46, 0x49, 0x4b),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0x17, 0x1b, 0x1d), 80, ANYTHING, 0) == Behind {
        darkest: spec_rgb(0x12, 0x15, 0x17),
        lightest: spec_rgb(0x46, 0x49, 0x4b),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0x17, 0x1b, 0x1d), 60, ANYTHING, 0) == Behind {
        darkest: spec_rgb(0x0d, 0x10, 0x11),
        lightest: spec_rgb(0x74, 0x77, 0x78),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0x17, 0x1b, 0x1d), 60, ANYTHING, 10) == Behind {
        darkest: spec_rgb(0x0b, 0x0e, 0x0f),
        lightest: spec_rgb(0x82, 0x85, 0x86),
    }) by (compute_only);
    assert(spec_shown(
        spec_rgb(0x17, 0x1b, 0x1d),
        60,
        Behind { darkest: spec_rgb(0x10, 0x10, 0x10), lightest: spec_rgb(0x80, 0x80, 0x80) },
        10,
    ) == Behind { darkest: spec_rgb(0x12, 0x13, 0x14), lightest: spec_rgb(0x54, 0x57, 0x58) })
        by (compute_only);
    assert(spec_shown(
        spec_rgb(0x17, 0x1b, 0x1d),
        0,
        Behind { darkest: spec_rgb(0x10, 0x10, 0x10), lightest: spec_rgb(0x80, 0x80, 0x80) },
        0,
    ) == Behind { darkest: spec_rgb(0x10, 0x10, 0x10), lightest: spec_rgb(0x80, 0x80, 0x80) })
        by (compute_only);
    assert(spec_shown(
        spec_rgb(0x17, 0x1b, 0x1d),
        255,
        Behind { darkest: spec_rgb(0x10, 0x10, 0x10), lightest: spec_rgb(0x80, 0x80, 0x80) },
        0,
    ) == Behind { darkest: spec_rgb(0x17, 0x1b, 0x1d), lightest: spec_rgb(0x17, 0x1b, 0x1d) })
        by (compute_only);
    assert(spec_shown(spec_rgb(0x17, 0x1b, 0x1d), 100, ANYTHING, 0) == Behind {
        darkest: spec_rgb(0x17, 0x1b, 0x1d),
        lightest: spec_rgb(0x17, 0x1b, 0x1d),
    }) by (compute_only);
}

/// TW-14 with TW-5, in values: the muted text on the raised surface of Kyubi's
/// own dark theme, over anything and over the shades of its panels.
proof fn lemma_cards_on_the_dark_surface()
    ensures
        ({
            let rgb = |red: u8, green: u8, blue: u8| Rgb { red, green, blue };
            let shades = |darkest: Rgb, lightest: Rgb| Behind { darkest, lightest };
            let card = |behind: Behind|
                spec_cover(
                    rgb(0x1f, 0x24, 0x27),
                    seq![rgb(0x9c, 0xaa, 0xb0)],
                    Contrast::FourAndAHalf,
                    0,
                    behind,
                );
            &&& card(ANYTHING) == 89
            &&& card(shades(rgb(0x13, 0x16, 0x18), rgb(0x3a, 0x3e, 0x3f))) == 0
            &&& card(shades(rgb(0x0d, 0x10, 0x11), rgb(0x74, 0x77, 0x78))) == 69
            &&& card(shades(rgb(0x0b, 0x0e, 0x0f), rgb(0x82, 0x85, 0x86))) == 74
            &&& card(shades(rgb(0x12, 0x13, 0x14), rgb(0x54, 0x57, 0x58))) == 50
        }),
{
    let rgb = |red: u8, green: u8, blue: u8| Rgb { red, green, blue };
    let shades = |darkest: Rgb, lightest: Rgb| Behind { darkest, lightest };
    let raised = rgb(0x1f, 0x24, 0x27);
    let muted = rgb(0x9c, 0xaa, 0xb0);
    lemma_hs7_linear_under_see_through_surfaces();
    lemma_hs7_linear_over_a_picture();
    lemma_hs7_linear_under_a_grain();
    lemma_one_ink_needs(raised, muted, 89, ANYTHING);
    lemma_what_is_wanted_counts(
        raised,
        muted,
        0,
        0,
        shades(rgb(0x13, 0x16, 0x18), rgb(0x3a, 0x3e, 0x3f)),
    );
    lemma_one_ink_needs(raised, muted, 69, shades(rgb(0x0d, 0x10, 0x11), rgb(0x74, 0x77, 0x78)));
    lemma_one_ink_needs(raised, muted, 74, shades(rgb(0x0b, 0x0e, 0x0f), rgb(0x82, 0x85, 0x86)));
    lemma_one_ink_needs(raised, muted, 50, shades(rgb(0x12, 0x13, 0x14), rgb(0x54, 0x57, 0x58)));
}

/// TW-13. The walk down ends on the greatest strength up to `strength` with
/// which every ink reads, or on 0.
proof fn lemma_grain_from(ground: Ground, inks: Seq<Rgb>, need: Contrast, strength: int)
    requires
        0 <= strength,
    ensures
        ({
            let found = spec_grain_from(ground, inks, need, strength);
            &&& 0 <= found <= strength
            &&& found > 0 ==> spec_all_read_grained(ground, inks, need, found)
            &&& forall|more: int|
                found < more <= strength ==> !#[trigger] spec_all_read_grained(
                    ground,
                    inks,
                    need,
                    more,
                )
        }),
    decreases strength,
{
    if strength > 0 && !spec_all_read_grained(ground, inks, need, strength) {
        lemma_grain_from(ground, inks, need, strength - 1);
    }
}

/// TW-13. With no grain on it a ground hides an ink exactly when it hides one
/// at its cover.
proof fn lemma_no_grain_hides_no_more(ground: Ground, inks: Seq<Rgb>, need: Contrast)
    ensures
        spec_all_read_grained(ground, inks, need, 0) <==> !spec_hides(
            ground.colour,
            inks,
            need,
            spec_percent(ground),
            ground.behind,
        ),
{
    lemma_seen_is_shown();
    if !spec_hides(ground.colour, inks, need, spec_percent(ground), ground.behind) {
        assert forall|i: int| 0 <= i < inks.len() implies spec_reads_grained(
            #[trigger] inks[i],
            ground,
            0,
            need,
        ) by {
            assert forall|shade: Rgb, seen: Rgb, speck: Rgb, strong: int, speckled: Rgb|
                spec_can_be_behind(ground.behind, shade) && #[trigger] spec_seen(
                    ground.colour,
                    spec_percent(ground),
                    shade,
                    seen,
                ) && 0 <= strong <= 0 && #[trigger] spec_seen(
                    speck,
                    strong,
                    seen,
                    speckled,
                ) implies spec_contrasts(inks[i], speckled, need) by {
                assert(speckled == seen);
                assert(spec_shows(ground.colour, spec_percent(ground), shade, seen));
            }
        }
    }
    if spec_all_read_grained(ground, inks, need, 0) {
        assert forall|i: int, shade: Rgb, seen: Rgb|
            0 <= i < inks.len() && spec_can_be_behind(ground.behind, shade)
                && #[trigger] spec_shows(
                ground.colour,
                spec_percent(ground),
                shade,
                seen,
            ) implies spec_contrasts(#[trigger] inks[i], seen, need) by {
            assert(spec_reads_grained(inks[i], ground, 0, need));
            assert(spec_seen(ground.colour, spec_percent(ground), shade, seen));
            assert(spec_seen(seen, 0, seen, seen));
        }
    }
}

/// TW-13. What the strength found does, in the words of `grain`'s contract.
proof fn lemma_what_a_grain_does(ground: Ground, inks: Seq<Rgb>, need: Contrast, most: int)
    requires
        0 <= most <= 100,
    ensures
        ({
            let found = spec_grain_from(ground, inks, need, most);
            let hidden = spec_hides(ground.colour, inks, need, spec_percent(ground), ground.behind);
            &&& 0 <= found <= most
            &&& found > 0 || !hidden ==> forall|
                i: int,
                shade: Rgb,
                seen: Rgb,
                speck: Rgb,
                strong: int,
                speckled: Rgb,
            |
                0 <= i < inks.len() && spec_can_be_behind(ground.behind, shade)
                    && #[trigger] spec_shows(ground.colour, spec_percent(ground), shade, seen) && 0
                    <= strong <= found && #[trigger] spec_shows(speck, strong, seen, speckled)
                    ==> spec_contrasts(#[trigger] inks[i], speckled, need)
            &&& forall|more: int|
                found < more <= most ==> #[trigger] spec_speck_hides(ground, inks, need, more)
            &&& hidden ==> found == 0
            &&& inks.len() == 0 ==> found == most
        }),
{
    let found = spec_grain_from(ground, inks, need, most);
    lemma_grain_from(ground, inks, need, most);
    lemma_no_grain_hides_no_more(ground, inks, need);
    lemma_seen_is_shown();
    if spec_all_read_grained(ground, inks, need, found) {
        assert(spec_all_read_grained(ground, inks, need, 0)) by {
            assert forall|i: int| 0 <= i < inks.len() implies spec_reads_grained(
                #[trigger] inks[i],
                ground,
                0,
                need,
            ) by {
                assert(spec_reads_grained(inks[i], ground, found, need));
            }
        }
        assert forall|i: int, shade: Rgb, seen: Rgb, speck: Rgb, strong: int, speckled: Rgb|
            0 <= i < inks.len() && spec_can_be_behind(ground.behind, shade)
                && #[trigger] spec_shows(ground.colour, spec_percent(ground), shade, seen) && 0
                <= strong <= found && #[trigger] spec_shows(
                speck,
                strong,
                seen,
                speckled,
            ) implies spec_contrasts(#[trigger] inks[i], speckled, need) by {
            assert(spec_reads_grained(inks[i], ground, found, need));
            assert(spec_seen(ground.colour, spec_percent(ground), shade, seen));
            assert(spec_seen(speck, strong, seen, speckled));
        }
    }
    assert forall|more: int| found < more <= most implies #[trigger] spec_speck_hides(
        ground,
        inks,
        need,
        more,
    ) by {
        assert(!spec_all_read_grained(ground, inks, need, more));
        let i = choose|i: int|
            0 <= i < inks.len() && !spec_reads_grained(#[trigger] inks[i], ground, more, need);
        let (shade, seen, speck, strong, speckled) = choose|
            shade: Rgb,
            seen: Rgb,
            speck: Rgb,
            strong: int,
            speckled: Rgb,
        |
            spec_can_be_behind(ground.behind, shade) && #[trigger] spec_seen(
                ground.colour,
                spec_percent(ground),
                shade,
                seen,
            ) && 0 <= strong <= more && #[trigger] spec_seen(speck, strong, seen, speckled)
                && !spec_contrasts(inks[i], speckled, need);
        // The same colour can be seen with a speck of just this strength.
        lemma_shown_is_among_the_shades(ground, more, shade, seen, speck, strong, speckled);
        let shown = lemma_shown_with_a_grain(ground, more, speckled);
        assert(spec_shows(ground.colour, spec_percent(ground), shown.0, shown.1));
        assert(spec_shows(shown.2, more, shown.1, speckled));
    }
}

/// TW-13 with TW-5. On a solid ground a grain of `strength` percent shows
/// what the ground shows over anything where it lacks as much cover.
proof fn lemma_a_solid_ground_with_a_grain(
    ground: Ground,
    inks: Seq<Rgb>,
    need: Contrast,
    strength: int,
)
    requires
        ground.cover >= 100,
        0 <= strength <= 100,
    ensures
        spec_all_read_grained(ground, inks, need, strength) <==> spec_all_read(
            ground.colour,
            inks,
            need,
            100 - strength,
            ANYTHING,
        ),
{
    let rest = 100 - strength;
    lemma_the_ends_with_a_grain(ground, strength);
    assert(100 - rest == strength);
    let shades = spec_seen_on(ground, strength);
    lemma_solid_ends(ground);
    assert(spec_darkest_behind(ANYTHING) == ANYTHING.darkest);
    assert(spec_lightest_behind(ANYTHING) == ANYTHING.lightest);
    assert(shades.darkest == spec_darkest(ground.colour, rest, ANYTHING));
    assert(shades.lightest == spec_lightest(ground.colour, rest, ANYTHING));
    assert forall|i: int| 0 <= i < inks.len() implies (spec_reads_grained(
        #[trigger] inks[i],
        ground,
        strength,
        need,
    ) <==> spec_reads_over(inks[i], ground.colour, rest, need, ANYTHING)) by {
        lemma_tw13_the_two_ends_decide(inks[i], ground, strength, need);
        lemma_tw4_the_two_ends_decide(inks[i], ground.colour, rest, need, ANYTHING);
    }
}

/// TW-13 with TW-5. So the two searches on a solid ground go the same way,
/// the one down and the other up.
proof fn lemma_a_grain_takes_the_rest(ground: Ground, inks: Seq<Rgb>, need: Contrast, strength: int)
    requires
        ground.cover >= 100,
        0 <= strength <= 100,
    ensures
        spec_grain_from(ground, inks, need, strength) == 100 - spec_cover_from(
            ground.colour,
            inks,
            need,
            100 - strength,
            ANYTHING,
        ),
    decreases strength,
{
    if strength > 0 {
        lemma_a_solid_ground_with_a_grain(ground, inks, need, strength);
        lemma_a_grain_takes_the_rest(ground, inks, need, strength - 1);
    }
}

/// TW-13. A strength is the one found when every ink reads with it and some
/// ink does not with one percent more.
proof fn lemma_the_strongest_that_reads(
    ground: Ground,
    inks: Seq<Rgb>,
    need: Contrast,
    wanted: int,
    found: int,
)
    requires
        0 <= found <= wanted,
        found <= 100,
        found > 0 ==> spec_all_read_grained(ground, inks, need, found),
        found < wanted && found < 100 ==> !spec_all_read_grained(ground, inks, need, found + 1),
    ensures
        spec_grain(ground, inks, need, wanted) == found,
{
    let most = if wanted > 100 {
        100
    } else {
        wanted
    };
    let answer = spec_grain_from(ground, inks, need, most);
    lemma_grain_from(ground, inks, need, most);
    if answer > found {
        assert forall|i: int| 0 <= i < inks.len() implies spec_reads_grained(
            #[trigger] inks[i],
            ground,
            found + 1,
            need,
        ) by {
            assert(spec_reads_grained(inks[i], ground, answer, need));
        }
        assert(spec_all_read_grained(ground, inks, need, found + 1));
    }
}

/// A colour by its channels, for the examples.
spec fn spec_rgb(red: u8, green: u8, blue: u8) -> Rgb {
    Rgb { red, green, blue }
}

/// TW-14. What is seen of a colour at a cover with a grain on it, for the
/// examples.
spec fn spec_shown(colour: Rgb, cover: u8, behind: Behind, strength: int) -> Behind {
    spec_seen_on(Ground { colour, cover, behind }, strength)
}

/// TW-13. Whether an ink reads at 4.5:1 over shades with nothing between, by
/// the channels of the two ends.
spec fn spec_reads_among_by_channels(ink: Rgb, shades: Behind) -> bool {
    2 * spec_light(ink) >= 9 * spec_light(shades.lightest) || 2 * spec_light(shades.darkest) >= 9
        * spec_light(ink)
}

/// TW-13. One ink with a grain at 4.5:1, by the channels of the two ends.
proof fn lemma_grained_by_channels(ground: Ground, ink: Rgb, strength: int)
    requires
        0 <= strength <= 100,
    ensures
        spec_all_read_grained(ground, seq![ink], Contrast::FourAndAHalf, strength)
            <==> spec_reads_among_by_channels(ink, spec_seen_on(ground, strength)),
{
    let shades = spec_seen_on(ground, strength);
    lemma_the_ends_with_a_grain(ground, strength);
    lemma_all_read_among_the_shades(ground, seq![ink], Contrast::FourAndAHalf, strength);
    lemma_by_channels(ground.colour, ink, 0, shades);
    lemma_nothing_between(ground.colour, shades);
}

/// TW-13. One ink leaves `found` percent at 4.5:1, by the shades `at` that are
/// seen at that strength and `above` at one percent more.
proof fn lemma_one_ink_leaves(ground: Ground, ink: Rgb, found: int, at: Behind, above: Behind)
    requires
        0 <= found < 100,
        spec_seen_on(ground, found) == at,
        spec_seen_on(ground, found + 1) == above,
        found > 0 ==> spec_reads_among_by_channels(ink, at),
        !spec_reads_among_by_channels(ink, above),
    ensures
        spec_grain(ground, seq![ink], Contrast::FourAndAHalf, 100) == found,
{
    lemma_grained_by_channels(ground, ink, found);
    lemma_grained_by_channels(ground, ink, found + 1);
    lemma_the_strongest_that_reads(ground, seq![ink], Contrast::FourAndAHalf, 100, found);
}

/// TW-13, in values: the examples on black, white and `#777777`.
proof fn lemma_grains_on_greys()
    ensures
        ({
            let grey = |v: u8| Rgb { red: v, green: v, blue: v };
            let of = |colour: Rgb, cover: u8, behind: Behind, ink: Rgb|
                spec_grain(
                    Ground { colour, cover, behind },
                    seq![ink],
                    Contrast::FourAndAHalf,
                    100,
                );
            &&& of(grey(0), 100, ANYTHING, grey(255)) == 46
            &&& of(grey(0), 80, ANYTHING, grey(255)) == 32
            &&& of(grey(0), 54, ANYTHING, grey(255)) == 0
            &&& of(grey(255), 100, ANYTHING, grey(0)) == 54
            &&& of(grey(255), 80, ANYTHING, grey(0)) == 42
            &&& of(grey(0), 100, ANYTHING, grey(0x76)) == 1
            &&& of(grey(0x77), 100, ANYTHING, grey(255)) == 0
        }),
{
    assert(spec_shown(spec_rgb(0x00, 0x00, 0x00), 100, ANYTHING, 46) == Behind {
        darkest: spec_rgb(0x00, 0x00, 0x00),
        lightest: spec_rgb(0x76, 0x76, 0x76),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0x00, 0x00, 0x00), 100, ANYTHING, 47) == Behind {
        darkest: spec_rgb(0x00, 0x00, 0x00),
        lightest: spec_rgb(0x78, 0x78, 0x78),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0x00, 0x00, 0x00), 80, ANYTHING, 32) == Behind {
        darkest: spec_rgb(0x00, 0x00, 0x00),
        lightest: spec_rgb(0x75, 0x75, 0x75),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0x00, 0x00, 0x00), 80, ANYTHING, 33) == Behind {
        darkest: spec_rgb(0x00, 0x00, 0x00),
        lightest: spec_rgb(0x77, 0x77, 0x77),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0x00, 0x00, 0x00), 54, ANYTHING, 0) == Behind {
        darkest: spec_rgb(0x00, 0x00, 0x00),
        lightest: spec_rgb(0x76, 0x76, 0x76),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0x00, 0x00, 0x00), 54, ANYTHING, 1) == Behind {
        darkest: spec_rgb(0x00, 0x00, 0x00),
        lightest: spec_rgb(0x78, 0x78, 0x78),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0xff, 0xff, 0xff), 100, ANYTHING, 54) == Behind {
        darkest: spec_rgb(0x75, 0x75, 0x75),
        lightest: spec_rgb(0xff, 0xff, 0xff),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0xff, 0xff, 0xff), 100, ANYTHING, 55) == Behind {
        darkest: spec_rgb(0x72, 0x72, 0x72),
        lightest: spec_rgb(0xff, 0xff, 0xff),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0xff, 0xff, 0xff), 80, ANYTHING, 42) == Behind {
        darkest: spec_rgb(0x76, 0x76, 0x76),
        lightest: spec_rgb(0xff, 0xff, 0xff),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0xff, 0xff, 0xff), 80, ANYTHING, 43) == Behind {
        darkest: spec_rgb(0x74, 0x74, 0x74),
        lightest: spec_rgb(0xff, 0xff, 0xff),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0x00, 0x00, 0x00), 100, ANYTHING, 1) == Behind {
        darkest: spec_rgb(0x00, 0x00, 0x00),
        lightest: spec_rgb(0x03, 0x03, 0x03),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0x00, 0x00, 0x00), 100, ANYTHING, 2) == Behind {
        darkest: spec_rgb(0x00, 0x00, 0x00),
        lightest: spec_rgb(0x06, 0x06, 0x06),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0x77, 0x77, 0x77), 100, ANYTHING, 0) == Behind {
        darkest: spec_rgb(0x77, 0x77, 0x77),
        lightest: spec_rgb(0x77, 0x77, 0x77),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0x77, 0x77, 0x77), 100, ANYTHING, 1) == Behind {
        darkest: spec_rgb(0x75, 0x75, 0x75),
        lightest: spec_rgb(0x79, 0x79, 0x79),
    }) by (compute_only);
    let grey = |v: u8| Rgb { red: v, green: v, blue: v };
    let on = |colour: Rgb, cover: u8, behind: Behind| Ground { colour, cover, behind };
    let rgb = |red: u8, green: u8, blue: u8| Rgb { red, green, blue };
    let shades = |darkest: Rgb, lightest: Rgb| Behind { darkest, lightest };
    lemma_hs7_linear_under_see_through_surfaces();
    lemma_hs7_linear_under_a_grain();
    lemma_one_ink_leaves(
        on(grey(0), 100, ANYTHING),
        grey(255),
        46,
        shades(rgb(0x00, 0x00, 0x00), rgb(0x76, 0x76, 0x76)),
        shades(rgb(0x00, 0x00, 0x00), rgb(0x78, 0x78, 0x78)),
    );
    lemma_one_ink_leaves(
        on(grey(0), 80, ANYTHING),
        grey(255),
        32,
        shades(rgb(0x00, 0x00, 0x00), rgb(0x75, 0x75, 0x75)),
        shades(rgb(0x00, 0x00, 0x00), rgb(0x77, 0x77, 0x77)),
    );
    lemma_one_ink_leaves(
        on(grey(0), 54, ANYTHING),
        grey(255),
        0,
        shades(rgb(0x00, 0x00, 0x00), rgb(0x76, 0x76, 0x76)),
        shades(rgb(0x00, 0x00, 0x00), rgb(0x78, 0x78, 0x78)),
    );
    lemma_one_ink_leaves(
        on(grey(255), 100, ANYTHING),
        grey(0),
        54,
        shades(rgb(0x75, 0x75, 0x75), rgb(0xff, 0xff, 0xff)),
        shades(rgb(0x72, 0x72, 0x72), rgb(0xff, 0xff, 0xff)),
    );
    lemma_one_ink_leaves(
        on(grey(255), 80, ANYTHING),
        grey(0),
        42,
        shades(rgb(0x76, 0x76, 0x76), rgb(0xff, 0xff, 0xff)),
        shades(rgb(0x74, 0x74, 0x74), rgb(0xff, 0xff, 0xff)),
    );
    lemma_one_ink_leaves(
        on(grey(0), 100, ANYTHING),
        grey(0x76),
        1,
        shades(rgb(0x00, 0x00, 0x00), rgb(0x03, 0x03, 0x03)),
        shades(rgb(0x00, 0x00, 0x00), rgb(0x06, 0x06, 0x06)),
    );
    lemma_one_ink_leaves(
        on(grey(0x77), 100, ANYTHING),
        grey(255),
        0,
        shades(rgb(0x77, 0x77, 0x77), rgb(0x77, 0x77, 0x77)),
        shades(rgb(0x75, 0x75, 0x75), rgb(0x79, 0x79, 0x79)),
    );
}

/// TW-13, in values: the muted text on the surface of Kyubi's own dark theme,
/// over anything.
proof fn lemma_grains_with_the_dark_muted_text()
    ensures
        ({
            let dark = Rgb { red: 0x17, green: 0x1b, blue: 0x1d };
            let on_dark = Rgb { red: 0x9c, green: 0xaa, blue: 0xb0 };
            let of = |colour: Rgb, cover: u8, behind: Behind, ink: Rgb|
                spec_grain(
                    Ground { colour, cover, behind },
                    seq![ink],
                    Contrast::FourAndAHalf,
                    100,
                );
            &&& of(dark, 90, ANYTHING, on_dark) == 5
            &&& of(dark, 85, ANYTHING, on_dark) == 0
        }),
{
    assert(spec_shown(spec_rgb(0x17, 0x1b, 0x1d), 90, ANYTHING, 5) == Behind {
        darkest: spec_rgb(0x13, 0x16, 0x18),
        lightest: spec_rgb(0x3a, 0x3d, 0x3f),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0x17, 0x1b, 0x1d), 90, ANYTHING, 6) == Behind {
        darkest: spec_rgb(0x12, 0x16, 0x18),
        lightest: spec_rgb(0x3c, 0x3f, 0x41),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0x17, 0x1b, 0x1d), 85, ANYTHING, 0) == Behind {
        darkest: spec_rgb(0x13, 0x16, 0x18),
        lightest: spec_rgb(0x3a, 0x3e, 0x3f),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0x17, 0x1b, 0x1d), 85, ANYTHING, 1) == Behind {
        darkest: spec_rgb(0x12, 0x15, 0x17),
        lightest: spec_rgb(0x3c, 0x40, 0x41),
    }) by (compute_only);
    let dark = Rgb { red: 0x17, green: 0x1b, blue: 0x1d };
    let on_dark = Rgb { red: 0x9c, green: 0xaa, blue: 0xb0 };
    let on = |colour: Rgb, cover: u8, behind: Behind| Ground { colour, cover, behind };
    let rgb = |red: u8, green: u8, blue: u8| Rgb { red, green, blue };
    let shades = |darkest: Rgb, lightest: Rgb| Behind { darkest, lightest };
    lemma_hs7_linear_under_see_through_surfaces();
    lemma_hs7_linear_over_a_picture();
    lemma_hs7_linear_under_a_grain();
    lemma_one_ink_leaves(
        on(dark, 90, ANYTHING),
        on_dark,
        5,
        shades(rgb(0x13, 0x16, 0x18), rgb(0x3a, 0x3d, 0x3f)),
        shades(rgb(0x12, 0x16, 0x18), rgb(0x3c, 0x3f, 0x41)),
    );
    lemma_one_ink_leaves(
        on(dark, 85, ANYTHING),
        on_dark,
        0,
        shades(rgb(0x13, 0x16, 0x18), rgb(0x3a, 0x3e, 0x3f)),
        shades(rgb(0x12, 0x15, 0x17), rgb(0x3c, 0x40, 0x41)),
    );
}

/// TW-13, in values: the same over a picture and over a faint pattern.
proof fn lemma_grains_over_a_picture()
    ensures
        ({
            let grey = |v: u8| Rgb { red: v, green: v, blue: v };
            let dark = Rgb { red: 0x17, green: 0x1b, blue: 0x1d };
            let on_dark = Rgb { red: 0x9c, green: 0xaa, blue: 0xb0 };
            let dark_pattern = Rgb { red: 0x2d, green: 0x36, blue: 0x3a };
            let picture = Behind { darkest: grey(0x10), lightest: grey(0x80) };
            let pattern = Behind { darkest: dark, lightest: dark_pattern };
            let of = |colour: Rgb, cover: u8, behind: Behind, ink: Rgb|
                spec_grain(
                    Ground { colour, cover, behind },
                    seq![ink],
                    Contrast::FourAndAHalf,
                    100,
                );
            &&& of(dark, 80, picture, on_dark) == 6
            &&& of(dark, 0, pattern, on_dark) == 4
        }),
{
    assert(spec_shown(
        spec_rgb(0x17, 0x1b, 0x1d),
        80,
        Behind { darkest: spec_rgb(0x10, 0x10, 0x10), lightest: spec_rgb(0x80, 0x80, 0x80) },
        6,
    ) == Behind { darkest: spec_rgb(0x13, 0x16, 0x18), lightest: spec_rgb(0x39, 0x3d, 0x3e) })
        by (compute_only);
    assert(spec_shown(
        spec_rgb(0x17, 0x1b, 0x1d),
        80,
        Behind { darkest: spec_rgb(0x10, 0x10, 0x10), lightest: spec_rgb(0x80, 0x80, 0x80) },
        7,
    ) == Behind { darkest: spec_rgb(0x13, 0x16, 0x18), lightest: spec_rgb(0x3b, 0x3f, 0x40) })
        by (compute_only);
    assert(spec_shown(
        spec_rgb(0x17, 0x1b, 0x1d),
        0,
        Behind { darkest: spec_rgb(0x17, 0x1b, 0x1d), lightest: spec_rgb(0x2d, 0x36, 0x3a) },
        4,
    ) == Behind { darkest: spec_rgb(0x16, 0x19, 0x1b), lightest: spec_rgb(0x36, 0x3f, 0x42) })
        by (compute_only);
    assert(spec_shown(
        spec_rgb(0x17, 0x1b, 0x1d),
        0,
        Behind { darkest: spec_rgb(0x17, 0x1b, 0x1d), lightest: spec_rgb(0x2d, 0x36, 0x3a) },
        5,
    ) == Behind { darkest: spec_rgb(0x15, 0x19, 0x1b), lightest: spec_rgb(0x38, 0x41, 0x44) })
        by (compute_only);
    let grey = |v: u8| Rgb { red: v, green: v, blue: v };
    let dark = Rgb { red: 0x17, green: 0x1b, blue: 0x1d };
    let on_dark = Rgb { red: 0x9c, green: 0xaa, blue: 0xb0 };
    let dark_pattern = Rgb { red: 0x2d, green: 0x36, blue: 0x3a };
    let picture = Behind { darkest: grey(0x10), lightest: grey(0x80) };
    let pattern = Behind { darkest: dark, lightest: dark_pattern };
    let on = |colour: Rgb, cover: u8, behind: Behind| Ground { colour, cover, behind };
    let rgb = |red: u8, green: u8, blue: u8| Rgb { red, green, blue };
    let shades = |darkest: Rgb, lightest: Rgb| Behind { darkest, lightest };
    lemma_hs7_linear_under_see_through_surfaces();
    lemma_hs7_linear_over_a_picture();
    lemma_hs7_linear_under_a_grain();
    lemma_one_ink_leaves(
        on(dark, 80, picture),
        on_dark,
        6,
        shades(rgb(0x13, 0x16, 0x18), rgb(0x39, 0x3d, 0x3e)),
        shades(rgb(0x13, 0x16, 0x18), rgb(0x3b, 0x3f, 0x40)),
    );
    lemma_one_ink_leaves(
        on(dark, 0, pattern),
        on_dark,
        4,
        shades(rgb(0x16, 0x19, 0x1b), rgb(0x36, 0x3f, 0x42)),
        shades(rgb(0x15, 0x19, 0x1b), rgb(0x38, 0x41, 0x44)),
    );
}

/// TW-13, in values: the muted text on the surface of the light one.
proof fn lemma_grains_with_the_light_muted_text()
    ensures
        ({
            let light = Rgb { red: 0xf7, green: 0xf9, blue: 0xf9 };
            let on_light = Rgb { red: 0x4b, green: 0x58, blue: 0x5e };
            let of = |colour: Rgb, cover: u8, behind: Behind, ink: Rgb|
                spec_grain(
                    Ground { colour, cover, behind },
                    seq![ink],
                    Contrast::FourAndAHalf,
                    100,
                );
            &&& of(light, 100, ANYTHING, on_light) == 18
            &&& of(light, 90, ANYTHING, on_light) == 9
            &&& of(light, 82, ANYTHING, on_light) == 0
        }),
{
    assert(spec_shown(spec_rgb(0xf7, 0xf9, 0xf9), 100, ANYTHING, 18) == Behind {
        darkest: spec_rgb(0xca, 0xcc, 0xcc),
        lightest: spec_rgb(0xf9, 0xfb, 0xfb),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0xf7, 0xf9, 0xf9), 100, ANYTHING, 19) == Behind {
        darkest: spec_rgb(0xc8, 0xc9, 0xc9),
        lightest: spec_rgb(0xf9, 0xfb, 0xfb),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0xf7, 0xf9, 0xf9), 90, ANYTHING, 9) == Behind {
        darkest: spec_rgb(0xca, 0xcb, 0xcb),
        lightest: spec_rgb(0xf9, 0xfb, 0xfb),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0xf7, 0xf9, 0xf9), 90, ANYTHING, 10) == Behind {
        darkest: spec_rgb(0xc7, 0xc9, 0xc9),
        lightest: spec_rgb(0xf9, 0xfb, 0xfb),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0xf7, 0xf9, 0xf9), 82, ANYTHING, 0) == Behind {
        darkest: spec_rgb(0xca, 0xcc, 0xcc),
        lightest: spec_rgb(0xf9, 0xfb, 0xfb),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0xf7, 0xf9, 0xf9), 82, ANYTHING, 1) == Behind {
        darkest: spec_rgb(0xc7, 0xc9, 0xc9),
        lightest: spec_rgb(0xfa, 0xfc, 0xfc),
    }) by (compute_only);
    let light = Rgb { red: 0xf7, green: 0xf9, blue: 0xf9 };
    let on_light = Rgb { red: 0x4b, green: 0x58, blue: 0x5e };
    let on = |colour: Rgb, cover: u8, behind: Behind| Ground { colour, cover, behind };
    let rgb = |red: u8, green: u8, blue: u8| Rgb { red, green, blue };
    let shades = |darkest: Rgb, lightest: Rgb| Behind { darkest, lightest };
    lemma_hs7_linear_under_see_through_surfaces();
    lemma_hs7_linear_over_a_picture();
    lemma_hs7_linear_under_a_grain();
    lemma_one_ink_leaves(
        on(light, 100, ANYTHING),
        on_light,
        18,
        shades(rgb(0xca, 0xcc, 0xcc), rgb(0xf9, 0xfb, 0xfb)),
        shades(rgb(0xc8, 0xc9, 0xc9), rgb(0xf9, 0xfb, 0xfb)),
    );
    lemma_one_ink_leaves(
        on(light, 90, ANYTHING),
        on_light,
        9,
        shades(rgb(0xca, 0xcb, 0xcb), rgb(0xf9, 0xfb, 0xfb)),
        shades(rgb(0xc7, 0xc9, 0xc9), rgb(0xf9, 0xfb, 0xfb)),
    );
    lemma_one_ink_leaves(
        on(light, 82, ANYTHING),
        on_light,
        0,
        shades(rgb(0xca, 0xcc, 0xcc), rgb(0xf9, 0xfb, 0xfb)),
        shades(rgb(0xc7, 0xc9, 0xc9), rgb(0xfa, 0xfc, 0xfc)),
    );
}

/// TW-13, in values: white and the muted text together on the surface of
/// Kyubi's own dark theme.
proof fn lemma_grains_on_the_dark_surface(cover: u8)
    requires
        cover >= 100,
    ensures
        ({
            let ground = Ground {
                colour: Rgb { red: 0x17, green: 0x1b, blue: 0x1d },
                cover,
                behind: ANYTHING,
            };
            let white = Rgb { red: 255, green: 255, blue: 255 };
            let inks = seq![white, Rgb { red: 0x9c, green: 0xaa, blue: 0xb0 }];
            let text = Contrast::FourAndAHalf;
            &&& spec_grain(ground, inks, text, 100) == 15
            &&& spec_grain(ground, inks, text, 255) == 15
            &&& spec_grain(ground, inks, text, 15) == 15
            &&& spec_grain(ground, inks, text, 10) == 10
            &&& spec_grain(ground, inks, text, 0) == 0
        }),
{
    let colour = Rgb { red: 0x17, green: 0x1b, blue: 0x1d };
    let ground = Ground { colour, cover, behind: ANYTHING };
    let white = Rgb { red: 255, green: 255, blue: 255 };
    let muted = Rgb { red: 0x9c, green: 0xaa, blue: 0xb0 };
    let inks = seq![white, muted];
    let text = Contrast::FourAndAHalf;
    lemma_hs7_linear_under_see_through_surfaces();
    lemma_hs7_linear_over_a_picture();
    assert(spec_shown(spec_rgb(0x17, 0x1b, 0x1d), 100, ANYTHING, 15) == Behind {
        darkest: spec_rgb(0x13, 0x16, 0x18),
        lightest: spec_rgb(0x3a, 0x3e, 0x3f),
    }) by (compute_only);
    assert(spec_shown(spec_rgb(0x17, 0x1b, 0x1d), 100, ANYTHING, 16) == Behind {
        darkest: spec_rgb(0x13, 0x16, 0x18),
        lightest: spec_rgb(0x3d, 0x40, 0x42),
    }) by (compute_only);
    assert(spec_seen_on(ground, 15) == Behind {
        darkest: Rgb { red: 0x13, green: 0x16, blue: 0x18 },
        lightest: Rgb { red: 0x3a, green: 0x3e, blue: 0x3f },
    });
    assert(spec_seen_on(ground, 16) == Behind {
        darkest: Rgb { red: 0x13, green: 0x16, blue: 0x18 },
        lightest: Rgb { red: 0x3d, green: 0x40, blue: 0x42 },
    });
    assert(spec_reads_among_by_channels(white, spec_seen_on(ground, 15)));
    assert(spec_reads_among_by_channels(muted, spec_seen_on(ground, 15)));
    assert(!spec_reads_among_by_channels(muted, spec_seen_on(ground, 16)));
    lemma_grained_by_channels(ground, white, 15);
    lemma_grained_by_channels(ground, muted, 15);
    lemma_grained_by_channels(ground, muted, 16);
    assert(spec_reads_grained(seq![white][0], ground, 15, text));
    assert(spec_reads_grained(seq![muted][0], ground, 15, text));
    assert(inks[0] == white && inks[1] == muted);
    assert(spec_reads_grained(white, ground, 15, text));
    assert(spec_reads_grained(muted, ground, 15, text));
    assert(spec_all_read_grained(ground, inks, text, 15));
    assert(spec_all_read_grained(ground, inks, text, 10)) by {
        assert forall|i: int| 0 <= i < inks.len() implies spec_reads_grained(
            #[trigger] inks[i],
            ground,
            10,
            text,
        ) by {
            assert(spec_reads_grained(inks[i], ground, 15, text));
        }
    }
    assert(!spec_all_read_grained(ground, inks, text, 16)) by {
        if spec_all_read_grained(ground, inks, text, 16) {
            assert(spec_reads_grained(inks[1], ground, 16, text));
            assert(seq![muted][0] == muted && seq![muted].len() == 1);
            assert(spec_all_read_grained(ground, seq![muted], text, 16));
        }
    }
    lemma_the_strongest_that_reads(ground, inks, text, 100, 15);
    lemma_the_strongest_that_reads(ground, inks, text, 255, 15);
    lemma_the_strongest_that_reads(ground, inks, text, 15, 15);
    lemma_the_strongest_that_reads(ground, inks, text, 10, 10);
}

/// TW-13 with TW-10. With more shades behind it no grain on a ground is
/// stronger.
proof fn lemma_a_part_is_not_weaker(
    ground: Ground,
    more: Behind,
    inks: Seq<Rgb>,
    need: Contrast,
    wanted: int,
)
    requires
        forall|shade: Rgb| #[trigger]
            spec_can_be_behind(ground.behind, shade) ==> spec_can_be_behind(more, shade),
    ensures
        spec_grain(ground, inks, need, wanted) >= spec_grain(
            Ground { behind: more, ..ground },
            inks,
            need,
            wanted,
        ),
{
    let wider = Ground { behind: more, ..ground };
    let most = if wanted > 100 {
        100
    } else {
        wanted
    };
    if most > 0 {
        lemma_grain_from(ground, inks, need, most);
        lemma_grain_from(wider, inks, need, most);
        let found = spec_grain_from(wider, inks, need, most);
        if found > 0 {
            assert forall|i: int| 0 <= i < inks.len() implies spec_reads_grained(
                #[trigger] inks[i],
                ground,
                found,
                need,
            ) by {
                assert(spec_reads_grained(inks[i], wider, found, need));
            }
            assert(spec_all_read_grained(ground, inks, need, found));
        }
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

/// TW-1, in values: the table of the plan for native looks (D1222), with
/// D1008's clear. Windows from build 22621 has the wallpaper and the blur,
/// from build 17763 the blur, as macOS and a Wayland desktop with the
/// protocol have, and another desktop has neither. The last can still show
/// what is behind as it is, or not even that.
pub proof fn lemma_tw1_the_plans_table()
    ensures
        ({
            let new_windows = Can { mica: true, blur: true, clear: true };
            let no_mica = Can { mica: false, blur: true, clear: true };
            let clear_alone = Can { mica: false, blur: false, clear: true };
            let blur_alone = Can { mica: false, blur: true, clear: false };
            let nothing = Can { mica: false, blur: false, clear: false };
            let drawn = |effect: Effect, can: Can|
                spec_drawn(
                    Wanted { effect, own: false, in_high_contrast: false },
                    false,
                    false,
                    Transparency::On,
                    can,
                );
            &&& drawn(Effect::Solid, new_windows) is Solid
            &&& drawn(Effect::Mica, new_windows) is Mica
            &&& drawn(Effect::MicaAlt, new_windows) is MicaAlt
            &&& drawn(Effect::Acrylic, new_windows) is Blur
            &&& drawn(Effect::Vibrancy, new_windows) is Mica
            &&& drawn(Effect::LiquidGlass, new_windows) is Mica
            &&& drawn(Effect::Blur, new_windows) is Blur
            &&& drawn(Effect::Clear, new_windows) is Clear
            &&& drawn(Effect::Solid, no_mica) is Solid
            &&& drawn(Effect::Mica, no_mica) is Blur
            &&& drawn(Effect::MicaAlt, no_mica) is Blur
            &&& drawn(Effect::Acrylic, no_mica) is Blur
            &&& drawn(Effect::Vibrancy, no_mica) is Blur
            &&& drawn(Effect::LiquidGlass, no_mica) is Blur
            &&& drawn(Effect::Blur, no_mica) is Blur
            &&& drawn(Effect::Clear, no_mica) is Clear
            &&& drawn(Effect::Mica, clear_alone) is Solid
            &&& drawn(Effect::MicaAlt, clear_alone) is Solid
            &&& drawn(Effect::Acrylic, clear_alone) is Solid
            &&& drawn(Effect::Vibrancy, clear_alone) is Solid
            &&& drawn(Effect::LiquidGlass, clear_alone) is Solid
            &&& drawn(Effect::Blur, clear_alone) is Solid
            &&& drawn(Effect::Clear, clear_alone) is Clear
            &&& drawn(Effect::Clear, blur_alone) is Solid
            &&& drawn(Effect::Clear, nothing) is Solid
        }),
{
}

/// TW-2, in values: what D1008 lets forbid an effect, on a system that can
/// draw all of them. A theme's effect gives way to the system's setting and
/// to high contrast; the user's own does not give way to the setting, and
/// one that is wanted in high contrast is there; each of the two says
/// nothing of the other; and a picture hides what is behind the window,
/// whoever asks.
pub proof fn lemma_tw2_who_gives_way()
    ensures
        ({
            let all = Can { mica: true, blur: true, clear: true };
            let on = Transparency::On;
            let off = Transparency::Off;
            let unknown = Transparency::Unknown;
            let themes = Wanted { effect: Effect::Blur, own: false, in_high_contrast: false };
            let own = Wanted { effect: Effect::Mica, own: true, in_high_contrast: false };
            let themes_there = Wanted { effect: Effect::Blur, own: false, in_high_contrast: true };
            let own_there = Wanted { effect: Effect::Clear, own: true, in_high_contrast: true };
            // The system's setting.
            &&& spec_drawn(themes, false, false, on, all) is Blur
            &&& spec_drawn(themes, false, false, unknown, all) is Blur
            &&& spec_drawn(themes, false, false, off, all) is Solid
            &&& spec_drawn(own, false, false, unknown, all) is Mica
            &&& spec_drawn(
                own,
                false,
                false,
                off,
                all,
            ) is Mica
            // High contrast.
            &&& spec_drawn(themes, true, false, on, all) is Solid
            &&& spec_drawn(own, true, false, on, all) is Solid
            &&& spec_drawn(themes_there, true, false, on, all) is Blur
            &&& spec_drawn(themes_there, true, false, off, all) is Solid
            &&& spec_drawn(
                own_there,
                true,
                false,
                off,
                all,
            ) is Clear
            // A picture.
            &&& spec_drawn(themes, false, true, on, all) is Solid
            &&& spec_drawn(own_there, false, true, on, all) is Solid
            &&& spec_drawn(own_there, true, true, off, all) is Solid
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

/// TW-12, in values: D1008's table, with 70 percent for all. With `auto`
/// the bars and the navigator are see-through over the desktop, and the other
/// panels over a picture as well. Cards are solid. In the gaps the background
/// is as the bars are over the desktop, beside solid panels too, and bare
/// over a picture.
pub proof fn lemma_tw12_parts_in_values()
    ensures
        ({
            let auto = Opacities { all: 70, navigator: None, messages: None, cards: None };
            let given = Opacities {
                all: 70,
                navigator: Some(0),
                messages: Some(90),
                cards: Some(255),
            };
            let solid = Opacities {
                all: 0,
                navigator: Some(100),
                messages: Some(101),
                cards: Some(40),
            };
            let beyond = Opacities { all: 101, navigator: None, messages: None, cards: Some(0) };
            let made = |bars: u8, navigator: u8, messages: u8, cards: u8, gap: u8|
                Parts { bars, navigator, messages, cards, gap };
            // Over the desktop, and over a picture.
            &&& spec_parts(auto, false, true) == made(70, 70, 100, 100, 70)
            &&& spec_parts(auto, true, true) == made(
                70,
                70,
                70,
                100,
                0,
            )
            // What is given, on the desktop and on a picture alike.
            &&& spec_parts(given, false, true) == made(70, 0, 90, 100, 70)
            &&& spec_parts(given, true, true) == made(70, 0, 90, 100, 0)
            &&& spec_parts(solid, false, true) == made(0, 100, 100, 40, 0)
            &&& spec_parts(solid, true, true) == made(0, 100, 100, 40, 0)
            &&& spec_parts(beyond, false, true) == made(100, 100, 100, 0, 100)
            &&& spec_parts(beyond, true, true) == made(
                100,
                100,
                100,
                0,
                0,
            )
            // Nothing shows through.
            &&& spec_parts(given, false, false) == made(100, 100, 100, 100, 100)
            &&& spec_parts(solid, false, false) == made(100, 100, 100, 100, 100)
            &&& spec_parts(auto, false, false) == made(100, 100, 100, 100, 100)
        }),
{
}

/// TW-12. A value that is given changes its own part and nothing else, not
/// even the gap.
pub proof fn lemma_tw12_a_value_is_for_its_own_part(
    wanted: Opacities,
    navigator: Option<u8>,
    messages: Option<u8>,
    cards: Option<u8>,
    picture: bool,
    through: bool,
)
    ensures
        ({
            let before = spec_parts(wanted, picture, through);
            let of_navigator = spec_parts(Opacities { navigator, ..wanted }, picture, through);
            let of_messages = spec_parts(Opacities { messages, ..wanted }, picture, through);
            let of_cards = spec_parts(Opacities { cards, ..wanted }, picture, through);
            &&& of_navigator == Parts { navigator: of_navigator.navigator, ..before }
            &&& of_messages == Parts { messages: of_messages.messages, ..before }
            &&& of_cards == Parts { cards: of_cards.cards, ..before }
        }),
{
}

/// TW-12. In a window through which something shows only the opacity for all
/// and the picture move the gap: two wishes that have the first in common have
/// one gap, and over a picture any two have. And a picture moves nothing but
/// the gap and the other panels, and those only without a value of their own.
pub proof fn lemma_tw12_what_moves_the_gap(wanted: Opacities, other: Opacities, picture: bool)
    ensures
        wanted.all == other.all ==> spec_parts(wanted, picture, true).gap == spec_parts(
            other,
            picture,
            true,
        ).gap,
        spec_parts(wanted, true, true).gap == spec_parts(other, true, true).gap,
        ({
            let bare = spec_parts(wanted, false, true);
            let over = spec_parts(wanted, true, true);
            &&& over == Parts { messages: over.messages, gap: over.gap, ..bare }
            &&& wanted.messages is Some ==> over.messages == bare.messages
        }),
{
}

/// TW-15 with TW-12 and TW-16. In values, over the desktop: what the settings
/// give the navigator and the messages is that of the panels beside the centre
/// and in it, and a dock over the centre has neither, but what menus have. And
/// by default such a dock is solid, whatever else is wanted and wherever.
pub proof fn lemma_tw15_a_dock_over_the_centre_is_solid_by_default(
    wanted: Opacities,
    menus: Overlays,
    navigator: bool,
    picture: bool,
    through: bool,
    high_contrast: bool,
    transparency: Transparency,
)
    ensures
        ({
            let given = Opacities {
                all: 70,
                navigator: Some(0),
                messages: Some(90),
                cards: Some(40),
            };
            let made = spec_parts(given, false, true);
            &&& spec_panel_opacity(made, true, false, 60) == 0
            &&& spec_panel_opacity(made, false, false, 60) == 90
            &&& spec_panel_opacity(made, true, true, 60) == 60
            &&& spec_panel_opacity(made, false, true, 60) == 60
            &&& spec_panel_opacity(made, true, true, 100) == 100
            &&& spec_panel_opacity(made, false, true, 0) == 0
            &&& spec_panel_opacity(made, false, true, 101) == 100
        }),
        menus.opacity is None ==> spec_panel_opacity(
            spec_parts(wanted, picture, through),
            navigator,
            true,
            spec_overlays(menus, high_contrast, transparency),
        ) == 100,
{
}

/// TW-16, in values: what D1133 says of menus at 60 percent. A theme's opacity
/// gives way to the system's setting and to high contrast; the user's own does
/// not give way to the setting, and one that is wanted in high contrast is
/// there; and each of the two says nothing of the other.
pub proof fn lemma_tw16_overlays_in_values()
    ensures
        ({
            let on = Transparency::On;
            let off = Transparency::Off;
            let unknown = Transparency::Unknown;
            let menus = |opacity: Option<u8>, own: bool, in_high_contrast: bool|
                Overlays { opacity, own, in_high_contrast };
            let themes = menus(Some(60), false, false);
            let own = menus(Some(60), true, false);
            let themes_there = menus(Some(60), false, true);
            let own_there = menus(Some(60), true, true);
            // The system's setting.
            &&& spec_overlays(themes, false, on) == 60
            &&& spec_overlays(themes, false, unknown) == 60
            &&& spec_overlays(themes, false, off) == 100
            &&& spec_overlays(themes_there, false, off) == 100
            &&& spec_overlays(own, false, off) == 60
            // High contrast.
            &&& spec_overlays(themes, true, on) == 100
            &&& spec_overlays(own, true, on) == 100
            &&& spec_overlays(own, true, off) == 100
            &&& spec_overlays(themes_there, true, on) == 60
            &&& spec_overlays(themes_there, true, unknown) == 60
            &&& spec_overlays(themes_there, true, off) == 100
            &&& spec_overlays(own_there, true, off)
                == 60
            // The ends, and `auto`, which is solid whoever asks.
            &&& spec_overlays(menus(Some(0), false, false), false, on) == 0
            &&& spec_overlays(menus(Some(100), true, true), true, off) == 100
            &&& spec_overlays(menus(Some(101), false, false), false, on) == 100
            &&& spec_overlays(menus(Some(255), true, true), false, on) == 100
            &&& spec_overlays(menus(None, false, false), false, on) == 100
            &&& spec_overlays(menus(None, true, true), true, off) == 100
        }),
{
}

/// TW-16 with TW-1. Menus give way where an effect does that is wanted as
/// firmly, on a system that can draw it and without a picture: there they are
/// solid, and anywhere else they are as `auto` or a value has it.
pub proof fn lemma_tw16_menus_give_way_as_an_effect_does(
    wanted: Overlays,
    high_contrast: bool,
    transparency: Transparency,
)
    ensures
        ({
            let effect = Wanted {
                effect: Effect::Clear,
                own: wanted.own,
                in_high_contrast: wanted.in_high_contrast,
            };
            let can = Can { mica: false, blur: false, clear: true };
            let drawn = spec_drawn(effect, high_contrast, false, transparency, can);
            let answer = spec_overlays(wanted, high_contrast, transparency);
            &&& drawn is Solid ==> answer == 100
            &&& drawn is Clear ==> answer == spec_overlays(wanted, false, Transparency::On)
        }),
{
}

/// TW-13. An ink reads on a ground with a grain exactly when it has the
/// contrast on the darkest and on the lightest colour that can be seen and
/// does not lie between them (TW-4): black at full strength over the darkest
/// that is seen of the ground, rounded down, and white over the lightest,
/// rounded up.
pub proof fn lemma_tw13_the_two_ends_decide(ink: Rgb, ground: Ground, strength: int, need: Contrast)
    requires
        0 <= strength <= 100,
    ensures
        spec_reads_grained(ink, ground, strength, need) <==> ({
            let seen = Behind {
                darkest: spec_darkest(ground.colour, spec_percent(ground), ground.behind),
                lightest: spec_lightest(ground.colour, spec_percent(ground), ground.behind),
            };
            let darkest = spec_darkest(Rgb { red: 0, green: 0, blue: 0 }, strength, seen);
            let lightest = spec_lightest(Rgb { red: 255, green: 255, blue: 255 }, strength, seen);
            &&& spec_contrasts(ink, darkest, need)
            &&& spec_contrasts(ink, lightest, need)
            &&& spec_luminance(ink) <= spec_luminance(darkest) || spec_luminance(ink)
                >= spec_luminance(lightest)
        }),
{
    // What is at the two ends does not matter here, only that they are the
    // same ones.
    hide(spec_darkest);
    hide(spec_lightest);
    hide(spec_reads_over);
    hide(spec_reads_grained);
    let shades = spec_seen_on(ground, strength);
    let any = ground.colour;
    lemma_the_ends_with_a_grain(ground, strength);
    lemma_nothing_between(any, shades);
    lemma_read_among_the_shades(ink, ground, strength, need, any);
    lemma_tw4_the_two_ends_decide(ink, any, 0, need, shades);
}

/// TW-13. An ink that reads with a grain has the contrast on every colour
/// between the darkest and the lightest, channel by channel. So the answer
/// holds for a speck whose strength is no whole percentage, and for a system
/// that rounds the second mix in some other way.
pub proof fn lemma_tw13_anything_between_can_be_seen(
    ink: Rgb,
    ground: Ground,
    strength: int,
    need: Contrast,
    speckled: Rgb,
)
    requires
        0 <= strength <= 100,
        spec_reads_grained(ink, ground, strength, need),
        ({
            let darkest = spec_darkest(ground.colour, spec_percent(ground), ground.behind);
            let lightest = spec_lightest(ground.colour, spec_percent(ground), ground.behind);
            let between = |least: u8, value: u8, greatest: u8|
                (100 - strength) * least - 100 < 100 * value < 255 * strength + (100 - strength)
                    * greatest + 100;
            &&& between(darkest.red, speckled.red, lightest.red)
            &&& between(darkest.green, speckled.green, lightest.green)
            &&& between(darkest.blue, speckled.blue, lightest.blue)
        }),
    ensures
        spec_contrasts(ink, speckled, need),
{
    lemma_the_ends_with_a_grain(ground, strength);
    let shown = lemma_shown_with_a_grain(ground, strength, speckled);
}

/// TW-13 with TW-4. Without a grain the ground is seen as it is.
pub proof fn lemma_tw13_no_grain_is_the_ground_alone(ink: Rgb, ground: Ground, need: Contrast)
    ensures
        spec_reads_grained(ink, ground, 0, need) <==> spec_reads_over(
            ink,
            ground.colour,
            spec_percent(ground),
            need,
            ground.behind,
        ),
{
    lemma_no_grain_hides_no_more(ground, seq![ink], need);
    lemma_seen_is_shown();
    assert(seq![ink][0] == ink);
    if spec_reads_grained(ink, ground, 0, need) {
        assert(spec_all_read_grained(ground, seq![ink], need, 0));
        assert forall|shade: Rgb, seen: Rgb|
            spec_can_be_behind(ground.behind, shade) && #[trigger] spec_seen(
                ground.colour,
                spec_percent(ground),
                shade,
                seen,
            ) implies spec_contrasts(ink, seen, need) by {
            assert(spec_shows(ground.colour, spec_percent(ground), shade, seen));
            assert(spec_contrasts(seq![ink][0], seen, need));
        }
    }
}

/// TW-13 with TW-10. Where fewer shades can be behind a ground, a grain on it
/// is never weaker. So it is weakest over anything.
pub proof fn lemma_tw13_fewer_shades_never_weaken_it(
    ground: Ground,
    more: Behind,
    inks: Seq<Rgb>,
    need: Contrast,
    wanted: int,
)
    requires
        forall|shade: Rgb| #[trigger]
            spec_can_be_behind(ground.behind, shade) ==> spec_can_be_behind(more, shade),
    ensures
        spec_grain(ground, inks, need, wanted) >= spec_grain(
            Ground { behind: more, ..ground },
            inks,
            need,
            wanted,
        ) >= spec_grain(Ground { behind: ANYTHING, ..ground }, inks, need, wanted),
{
    lemma_a_part_is_not_weaker(ground, more, inks, need, wanted);
    lemma_a_part_is_not_weaker(Ground { behind: more, ..ground }, ANYTHING, inks, need, wanted);
}

/// TW-13, in values, at 4.5:1. White on black leaves room for 46 percent
/// where the black is solid, for 32 where it covers 80 percent of anything,
/// and for none at 54, which is the least cover that white needs there
/// (TW-5). Black on white leaves 54, and 42 at 80 percent. `#767676` on black
/// leaves one percent, and white cannot be read on `#777777` at all.
///
/// On the surface of Kyubi's own theme (TW-10) its muted text leaves 15
/// percent in the dark scheme and 18 in the light one where the surface is
/// solid, 5 and 9 where it covers 90 percent of anything, and none at the 85
/// and 82 that it needs there. Over a picture with shades from `#101010` to
/// `#808080` 80 percent of the dark surface leave 6, and over a faint pattern
/// it leaves 4 with no cover at all. What is wanted counts where it is less.
pub proof fn lemma_tw13_grains_in_values()
    ensures
        ({
            let grey = |v: u8| Rgb { red: v, green: v, blue: v };
            let text = Contrast::FourAndAHalf;
            let dark = Rgb { red: 0x17, green: 0x1b, blue: 0x1d };
            let on_dark = Rgb { red: 0x9c, green: 0xaa, blue: 0xb0 };
            let dark_pattern = Rgb { red: 0x2d, green: 0x36, blue: 0x3a };
            let light = Rgb { red: 0xf7, green: 0xf9, blue: 0xf9 };
            let on_light = Rgb { red: 0x4b, green: 0x58, blue: 0x5e };
            let picture = Behind { darkest: grey(0x10), lightest: grey(0x80) };
            let pattern = Behind { darkest: dark, lightest: dark_pattern };
            let of = |colour: Rgb, cover: u8, behind: Behind, ink: Rgb|
                spec_grain(Ground { colour, cover, behind }, seq![ink], text, 100);
            let most = |cover: u8, wanted: int|
                spec_grain(
                    Ground { colour: dark, cover, behind: ANYTHING },
                    seq![grey(255), on_dark],
                    text,
                    wanted,
                );
            &&& of(grey(0), 100, ANYTHING, grey(255)) == 46
            &&& of(grey(0), 80, ANYTHING, grey(255)) == 32
            &&& of(grey(0), 54, ANYTHING, grey(255)) == 0
            &&& of(grey(255), 100, ANYTHING, grey(0)) == 54
            &&& of(grey(255), 80, ANYTHING, grey(0)) == 42
            &&& of(grey(0), 100, ANYTHING, grey(0x76)) == 1
            &&& of(grey(0x77), 100, ANYTHING, grey(255)) == 0
            &&& of(dark, 90, ANYTHING, on_dark) == 5
            &&& of(dark, 85, ANYTHING, on_dark) == 0
            &&& of(dark, 80, picture, on_dark) == 6
            &&& of(dark, 0, pattern, on_dark) == 4
            &&& of(light, 100, ANYTHING, on_light) == 18
            &&& of(light, 90, ANYTHING, on_light) == 9
            &&& of(light, 82, ANYTHING, on_light) == 0
            &&& most(100, 100) == 15
            &&& most(100, 255) == 15
            &&& most(255, 15) == 15
            &&& most(100, 10) == 10
            &&& most(100, 0) == 0
        }),
{
    lemma_grains_on_greys();
    lemma_grains_with_the_dark_muted_text();
    lemma_grains_over_a_picture();
    lemma_grains_with_the_light_muted_text();
    lemma_grains_on_the_dark_surface(100);
    lemma_grains_on_the_dark_surface(255);
}

/// TW-14 with TW-5. Something of a colour of its own, such as a card, lies at
/// its cover on a panel with a grain. An ink reads on it over the shades that
/// are seen of the panel exactly when it has the contrast on whatever is seen
/// after all three mixes: the panel's, the speck's and the card's.
pub proof fn lemma_tw14_a_card_on_a_panel(
    ink: Rgb,
    card: Rgb,
    percent: int,
    need: Contrast,
    panel: Ground,
    strength: int,
)
    requires
        0 <= strength <= 100,
    ensures
        spec_reads_over(ink, card, percent, need, spec_seen_on(panel, strength)) <==> forall|
            shade: Rgb,
            seen: Rgb,
            speck: Rgb,
            strong: int,
            speckled: Rgb,
            shown: Rgb,
        |
            spec_can_be_behind(panel.behind, shade) && #[trigger] spec_shows(
                panel.colour,
                spec_percent(panel),
                shade,
                seen,
            ) && 0 <= strong <= strength && #[trigger] spec_shows(speck, strong, seen, speckled)
                && #[trigger] spec_shows(card, percent, speckled, shown) ==> spec_contrasts(
                ink,
                shown,
                need,
            ),
{
    let shades = spec_seen_on(panel, strength);
    lemma_seen_is_shown();
    if spec_reads_over(ink, card, percent, need, shades) {
        assert forall|shade: Rgb, seen: Rgb, speck: Rgb, strong: int, speckled: Rgb, shown: Rgb|
            spec_can_be_behind(panel.behind, shade) && #[trigger] spec_shows(
                panel.colour,
                spec_percent(panel),
                shade,
                seen,
            ) && 0 <= strong <= strength && #[trigger] spec_shows(speck, strong, seen, speckled)
                && #[trigger] spec_shows(card, percent, speckled, shown) implies spec_contrasts(
            ink,
            shown,
            need,
        ) by {
            lemma_shown_is_among_the_shades(panel, strength, shade, seen, speck, strong, speckled);
            assert(spec_seen(card, percent, speckled, shown));
        }
    } else {
        let (speckled, shown) = choose|speckled: Rgb, shown: Rgb|
            spec_can_be_behind(shades, speckled) && #[trigger] spec_seen(
                card,
                percent,
                speckled,
                shown,
            ) && !spec_contrasts(ink, shown, need);
        let below = lemma_shown_with_a_grain(panel, strength, speckled);
        assert(spec_shows(panel.colour, spec_percent(panel), below.0, below.1));
        assert(spec_shows(below.2, strength, below.1, speckled));
        assert(spec_shows(card, percent, speckled, shown));
    }
}

/// TW-14 with TW-10 and TW-13. Of a ground with fewer shades behind it and a
/// weaker grain on it no colour is seen that is not seen with more of both.
pub proof fn lemma_tw14_a_grain_never_shows_less(
    ground: Ground,
    more: Behind,
    strength: int,
    stronger: int,
    colour: Rgb,
)
    requires
        forall|shade: Rgb| #[trigger]
            spec_can_be_behind(ground.behind, shade) ==> spec_can_be_behind(more, shade),
        0 <= strength <= stronger <= 100,
        spec_can_be_behind(spec_seen_on(ground, strength), colour),
    ensures
        spec_can_be_behind(spec_seen_on(Ground { behind: more, ..ground }, stronger), colour),
{
    let shown = lemma_shown_with_a_grain(ground, strength, colour);
    lemma_shown_is_among_the_shades(
        Ground { behind: more, ..ground },
        stronger,
        shown.0,
        shown.1,
        shown.2,
        strength,
        colour,
    );
}

/// TW-14, in values, on the surface of Kyubi's own dark theme (TW-10). Two
/// mixes are not one: 80 percent of the surface with a grain of 10 percent show
/// `#101214` to `#595c5d`, and 72 percent of it alone `#101314` to `#585b5d`.
/// A solid surface with a grain of 20 percent shows what 80 percent of it show
/// over anything. A cover of 0 without a grain shows the picture.
///
/// Its raised surface, `#1f2427`, on which cards lie, needs 89 percent for the
/// muted text over anything. On a panel at 85 percent it needs none, on one at
/// 60 percent 69, with a grain of 10 percent on that 74, and over a picture
/// from `#101010` to `#808080` with that grain 50.
pub proof fn lemma_tw14_shades_in_values()
    ensures
        ({
            let grey = |v: u8| Rgb { red: v, green: v, blue: v };
            let rgb = |red: u8, green: u8, blue: u8| Rgb { red, green, blue };
            let picture = Behind { darkest: grey(0x10), lightest: grey(0x80) };
            let on = |cover: u8, behind: Behind, strength: int|
                spec_seen_on(Ground { colour: rgb(0x17, 0x1b, 0x1d), cover, behind }, strength);
            let shades = |darkest: Rgb, lightest: Rgb| Behind { darkest, lightest };
            let card = |behind: Behind|
                spec_cover(
                    rgb(0x1f, 0x24, 0x27),
                    seq![rgb(0x9c, 0xaa, 0xb0)],
                    Contrast::FourAndAHalf,
                    0,
                    behind,
                );
            &&& on(85, ANYTHING, 0) == shades(rgb(0x13, 0x16, 0x18), rgb(0x3a, 0x3e, 0x3f))
            &&& on(80, ANYTHING, 10) == shades(rgb(0x10, 0x12, 0x14), rgb(0x59, 0x5c, 0x5d))
            &&& on(72, ANYTHING, 0) == shades(rgb(0x10, 0x13, 0x14), rgb(0x58, 0x5b, 0x5d))
            &&& on(100, ANYTHING, 20) == on(80, ANYTHING, 0)
            &&& on(60, picture, 10) == shades(rgb(0x12, 0x13, 0x14), rgb(0x54, 0x57, 0x58))
            &&& on(0, picture, 0) == picture
            &&& on(255, picture, 0) == on(100, ANYTHING, 0)
            &&& card(ANYTHING) == 89
            &&& card(on(85, ANYTHING, 0)) == 0
            &&& card(on(60, ANYTHING, 0)) == 69
            &&& card(on(60, ANYTHING, 10)) == 74
            &&& card(on(60, picture, 10)) == 50
        }),
{
    lemma_shades_on_the_dark_surface();
    lemma_cards_on_the_dark_surface();
}

} // verus!
