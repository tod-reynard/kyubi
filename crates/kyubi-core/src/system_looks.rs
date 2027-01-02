// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the operating system says of looks and ease of use, and how far it
//! counts: less motion, less transparency, the size of text and the scroll
//! bars; which tables of a theme are for this desktop; which of the system's
//! colours are taken; and which font the system's own is.
//!
//! Component 201 of [verification.md](../../../docs/verification.md),
//! properties OW-1 to OW-9, from D1220 and D1221. The shell asks the system,
//! hands over what it said, and draws by the answers.
use crate::rich_text::Rgb;
use crate::see_through::Transparency;
#[cfg(verus_only)]
use crate::see_through::{Can, Overlays, Wanted, spec_drawn, spec_overlays};
use vstd::prelude::*;

verus! {

/// A setting that follows the operating system or decides alone.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Follow {
    /// As the system says.
    System,
    /// Yes, whatever the system says.
    On,
    /// No, whatever the system says.
    Off,
}

/// What the operating system says of a wish of the user's.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Says {
    /// It is wished for.
    Yes,
    /// It is not.
    No,
    /// The system has no such setting, or it could not be read.
    Unknown,
}

/// OW-1. Whether what the setting is about holds.
pub closed spec fn spec_follows(setting: Follow, says: Says) -> bool {
    match setting {
        Follow::On => true,
        Follow::Off => false,
        Follow::System => says is Yes,
    }
}

/// Decides whether what a setting is about holds, such as less motion.
///
/// OW-1: a setting that is on or off decides alone. One that follows the
/// system holds exactly where the system says yes, so not where it can't say.
pub fn follows(setting: Follow, says: Says) -> (r: bool)
    ensures
        r == spec_follows(setting, says),
        setting is On ==> r,
        setting is Off ==> !r,
        setting is System && says is Yes ==> r,
        setting is System && says is No ==> !r,
        setting is System && says is Unknown ==> !r,
{
    match setting {
        Follow::On => true,
        Follow::Off => false,
        Follow::System => match says {
            Says::Yes => true,
            Says::No | Says::Unknown => false,
        },
    }
}

/// OW-2. What `see_through` is told of transparency.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    /// What the system says, as far as the user lets it count.
    pub transparency: Transparency,
    /// Whether the effect or the opacity asked about counts as the user's own.
    pub own: bool,
    /// Whether a picture may lie behind everything.
    pub picture: bool,
}

/// OW-2. What is said of transparency for `less`, the setting for less of it.
pub closed spec fn spec_transparency(less: Follow, os: Transparency, own: bool) -> Seen {
    match less {
        Follow::System => Seen { transparency: os, own, picture: true },
        Follow::On => Seen { transparency: Transparency::Off, own: false, picture: false },
        Follow::Off => Seen { transparency: Transparency::On, own, picture: true },
    }
}

/// Decides what `see_through` is told of transparency, from the setting for
/// less of it, what the system says, and whether the effect or the opacity
/// asked about is the user's own.
///
/// OW-2: following the system changes nothing. Asked for, less transparency
/// is as if the system had its own off, no choice of the user's own gets
/// round it, and there is no picture either. Refused, it is as if the system
/// had its own on.
pub fn transparency(less: Follow, os: Transparency, own: bool) -> (r: Seen)
    ensures
        r == spec_transparency(less, os, own),
        less is System ==> r.transparency == os && r.own == own && r.picture,
        less is On ==> r.transparency is Off && !r.own && !r.picture,
        less is Off ==> r.transparency is On && r.own == own && r.picture,
{
    match less {
        Follow::System => Seen { transparency: os, own, picture: true },
        Follow::On => Seen { transparency: Transparency::Off, own: false, picture: false },
        Follow::Off => Seen { transparency: Transparency::On, own, picture: true },
    }
}

/// OW-2. Where less transparency is asked for here, a window is drawn in one
/// solid colour and menus are solid, whatever else is wanted.
pub proof fn lemma_ow2_less_is_nothing(
    os: Transparency,
    wanted: Wanted,
    menus: Overlays,
    high_contrast: bool,
    can: Can,
)
    ensures
        ({
            let seen = spec_transparency(Follow::On, os, wanted.own);
            let menu = spec_transparency(Follow::On, os, menus.own);
            &&& spec_drawn(
                Wanted { own: seen.own, ..wanted },
                high_contrast,
                seen.picture,
                seen.transparency,
                can,
            ) is Solid
            &&& spec_overlays(Overlays { own: menu.own, ..menus }, high_contrast, menu.transparency)
                == 100
        }),
{
    crate::see_through::lemma_tw1_and_tw16_off_is_solid(wanted, menus, high_contrast, can);
}

/// OW-3. The least size anything is drawn at, in percent: that of the setting
/// `appearance.size.zoom`.
pub const SIZE_MIN: u32 = 50;

/// OW-3. The greatest size anything is drawn at, in percent.
pub const SIZE_MAX: u32 = 300;

/// OW-3. A size kept within its bounds.
pub open spec fn spec_within(size: int) -> int {
    if size < SIZE_MIN {
        SIZE_MIN as int
    } else if size > SIZE_MAX {
        SIZE_MAX as int
    } else {
        size
    }
}

/// OW-3. The size everything is drawn at, in percent: the zoom times the
/// system's text size, to the nearest whole percent, halves up, and within
/// bounds. Without following the system, or where it says no text size, it is
/// the zoom alone.
pub closed spec fn spec_drawn_size(zoom: u32, text: Option<u32>, follow: bool) -> int {
    spec_within(
        match text {
            Some(text) if follow => (zoom * text + 50) / 100,
            _ => zoom as int,
        },
    )
}

/// Decides the size everything is drawn at, in percent, from the user's zoom,
/// the size of text in the system's settings, both in percent, and whether
/// the second counts. `None` is a system that has no such setting.
///
/// OW-3: the two are multiplied and kept from 50 to 300. OW-8: no number is
/// too large for it.
#[expect(clippy::cast_possible_truncation, reason = "at most SIZE_MAX here")]
pub fn drawn_size(zoom: u32, text: Option<u32>, follow: bool) -> (r: u32)
    ensures
        r == spec_drawn_size(zoom, text, follow),
        SIZE_MIN <= r <= SIZE_MAX,
        SIZE_MIN <= zoom <= SIZE_MAX && (!follow || text is None || text == Some(100u32)) ==> r
            == zoom,
{
    let size: u64 = match text {
        Some(text) if follow => {
            assert(zoom * text <= 0xffff_ffff * 0xffff_ffff) by (nonlinear_arith)
                requires
                    zoom <= 0xffff_ffff,
                    text <= 0xffff_ffff,
            ;
            (u64::from(zoom) * u64::from(text) + 50) / 100
        },
        _ => u64::from(zoom),
    };
    if size < u64::from(SIZE_MIN) {
        SIZE_MIN
    } else if size > u64::from(SIZE_MAX) {
        SIZE_MAX
    } else {
        size as u32
    }
}

/// OW-3. In values: a size that is said twice over, that is rounded, and that
/// runs into each bound.
pub proof fn lemma_ow3_in_values()
    ensures
        spec_drawn_size(100, Some(150), true) == 150,
        spec_drawn_size(100, Some(150), false) == 100,
        spec_drawn_size(110, Some(125), true) == 138,
        spec_drawn_size(90, Some(115), true) == 104,
        spec_drawn_size(200, Some(225), true) == 300,
        spec_drawn_size(50, Some(50), true) == 50,
        spec_drawn_size(50, Some(200), true) == 100,
        spec_drawn_size(90, None, true) == 90,
{
}

/// OW-3. Neither a greater zoom nor greater text makes anything smaller.
pub proof fn lemma_ow3_more_is_never_less(zoom: u32, more: u32, text: u32, larger: u32)
    requires
        zoom <= more,
        text <= larger,
    ensures
        spec_drawn_size(zoom, Some(text), true) <= spec_drawn_size(more, Some(larger), true),
        spec_drawn_size(zoom, Some(text), false) <= spec_drawn_size(more, Some(larger), false),
{
    assert(zoom * text <= more * larger) by (nonlinear_arith)
        requires
            zoom <= more,
            text <= larger,
    ;
}

/// The setting for scroll bars.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ScrollBars {
    /// As the system shows its own.
    System,
    /// They show when they are needed and then go.
    Overlay,
    /// They always show.
    Always,
}

/// How scroll bars show.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BarsShow {
    /// While something scrolls.
    Scrolling,
    /// While the pointer is over what scrolls, too.
    Hover,
    /// Always.
    Always,
}

/// OW-4. How scroll bars show.
pub closed spec fn spec_bars_show(
    setting: ScrollBars,
    system: BarsShow,
    windows: bool,
) -> BarsShow {
    match setting {
        ScrollBars::System => system,
        ScrollBars::Overlay => if windows {
            BarsShow::Hover
        } else {
            BarsShow::Scrolling
        },
        ScrollBars::Always => BarsShow::Always,
    }
}

/// Decides how scroll bars show, from the setting, how the system has them, and
/// whether it is Windows.
///
/// OW-4: only a setting that follows the system looks at how it has them.
/// Bars that go come back on Windows under the pointer too, as its own do, and
/// elsewhere with scrolling.
pub fn bars_show(setting: ScrollBars, system: BarsShow, windows: bool) -> (r: BarsShow)
    ensures
        r == spec_bars_show(setting, system, windows),
        setting is System ==> r == system,
        setting is Overlay && windows ==> r is Hover,
        setting is Overlay && !windows ==> r is Scrolling,
        setting is Always ==> r is Always,
{
    match setting {
        ScrollBars::System => system,
        ScrollBars::Overlay => if windows {
            BarsShow::Hover
        } else {
            BarsShow::Scrolling
        },
        ScrollBars::Always => BarsShow::Always,
    }
}

/// OW-5. The first place from `at` on that is set, if one is.
pub closed spec fn spec_first_there(there: Seq<bool>, at: int) -> Option<usize>
    decreases there.len() - at,
{
    if at < 0 || at >= there.len() {
        None
    } else if there[at] {
        Some(at as usize)
    } else {
        spec_first_there(there, at + 1)
    }
}

/// Decides which of the fonts that could be the system's own is taken:
/// `there` says of each whether it is installed, the most wanted one first.
///
/// OW-5: the first that is there, and none exactly where none is.
pub fn first_there(there: &[bool]) -> (r: Option<usize>)
    ensures
        r == spec_first_there(there@, 0),
        r matches Some(at) ==> at < there@.len() && there@[at as int] && forall|i: int|
            0 <= i < at ==> !#[trigger] there@[i],
        r is None ==> forall|i: int| 0 <= i < there@.len() ==> !#[trigger] there@[i],
{
    let mut at: usize = 0;
    while at < there.len()
        invariant
            at <= there@.len(),
            forall|i: int| 0 <= i < at ==> !#[trigger] there@[i],
            spec_first_there(there@, 0) == spec_first_there(there@, at as int),
        decreases there@.len() - at,
    {
        if there[at] {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// The desktop that Kyubi runs on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Desktop {
    /// Windows.
    Windows,
    /// macOS.
    MacOs,
    /// GNOME.
    Gnome,
    /// KDE Plasma.
    Kde,
    /// Any other desktop on Linux or FreeBSD.
    Linux,
}

/// A table `[platform.<name>]` of a theme file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PlatformTable {
    /// `windows`.
    Windows,
    /// `macos`.
    MacOs,
    /// `gnome`.
    Gnome,
    /// `kde`.
    Kde,
    /// `linux`.
    Linux,
}

/// OW-6. Whether a table is for a desktop: the one of its name is, and
/// `linux` is for every desktop of Linux and FreeBSD.
pub open spec fn spec_is_for(table: PlatformTable, desktop: Desktop) -> bool {
    match table {
        PlatformTable::Windows => desktop is Windows,
        PlatformTable::MacOs => desktop is MacOs,
        PlatformTable::Gnome => desktop is Gnome,
        PlatformTable::Kde => desktop is Kde,
        PlatformTable::Linux => desktop is Gnome || desktop is Kde || desktop is Linux,
    }
}

/// OW-6. The tables of a theme that count on a desktop, the first before the
/// second, and both before what the theme says for every system.
pub open spec fn spec_tables_for(desktop: Desktop) -> Seq<PlatformTable> {
    match desktop {
        Desktop::Windows => seq![PlatformTable::Windows],
        Desktop::MacOs => seq![PlatformTable::MacOs],
        Desktop::Gnome => seq![PlatformTable::Gnome, PlatformTable::Linux],
        Desktop::Kde => seq![PlatformTable::Kde, PlatformTable::Linux],
        Desktop::Linux => seq![PlatformTable::Linux],
    }
}

/// Decides which `[platform.*]` tables of a theme count on `desktop`, and in
/// what order.
///
/// OW-6: those that are for it and no other, the narrower one first.
pub fn tables_for(desktop: Desktop) -> (r: Vec<PlatformTable>)
    ensures
        r@ == spec_tables_for(desktop),
        forall|table: PlatformTable| #[trigger] r@.contains(table) <==> spec_is_for(table, desktop),
        r@.len() > 1 ==> r@.len() == 2 && r@[1] is Linux && !(r@[0] is Linux),
{
    let mut r: Vec<PlatformTable> = Vec::new();
    match desktop {
        Desktop::Windows => r.push(PlatformTable::Windows),
        Desktop::MacOs => r.push(PlatformTable::MacOs),
        Desktop::Gnome => {
            r.push(PlatformTable::Gnome);
            r.push(PlatformTable::Linux);
        },
        Desktop::Kde => {
            r.push(PlatformTable::Kde);
            r.push(PlatformTable::Linux);
        },
        Desktop::Linux => r.push(PlatformTable::Linux),
    }
    proof {
        assert(r@ =~= spec_tables_for(desktop));
        assert forall|table: PlatformTable| #[trigger]
            r@.contains(table) <==> spec_is_for(table, desktop) by {
            if spec_is_for(table, desktop) {
                assert(r@[0] == table || r@[1] == table);
            }
        }
    }
    r
}

/// The setting for the system's colours.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SystemColours {
    /// Where the theme asks for one.
    Theme,
    /// There, and the accent colour in every theme.
    Accent,
    /// Nowhere.
    Off,
}

/// A colour of the system's.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SystemColour {
    /// The colour.
    pub colour: Rgb,
    /// Whether it is one of a contrast theme that the user has chosen in the
    /// system's settings.
    pub of_contrast_theme: bool,
}

/// What a theme's colours are drawn for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DrawnFor {
    /// Whether the look is a high-contrast one (D400).
    pub high_contrast: bool,
    /// `appearance.window.in_high_contrast` (D1008).
    pub accent_there_too: bool,
    /// Whether the colours of the system's contrast theme count:
    /// `appearance.accessibility.contrast_theme_colours`.
    pub contrast_theme: bool,
}

/// OW-7. Whether a colour of the system's may be used in a look: one of a
/// contrast theme in high contrast alone, and only where those count, and any
/// other there only where that was asked for.
pub closed spec fn spec_fits(of_contrast_theme: bool, look: DrawnFor) -> bool {
    if of_contrast_theme {
        look.high_contrast && look.contrast_theme
    } else {
        !look.high_contrast || look.accent_there_too
    }
}

/// OW-7. The colour that a theme gets for `system(<role>, <fallback>)`.
pub closed spec fn spec_takes(
    setting: SystemColours,
    look: DrawnFor,
    given: Option<SystemColour>,
    fallback: Option<Rgb>,
) -> Option<Rgb> {
    match given {
        Some(of_system) if !(setting is Off) && spec_fits(
            of_system.of_contrast_theme,
            look,
        ) => Some(of_system.colour),
        _ => fallback,
    }
}

/// Decides the colour that a theme gets where it asks for one of the
/// system's: `given` is what the system has, and `fallback` what the theme
/// wants without it. `None` leaves it to the next theme (TV-5).
///
/// OW-7: the system's very colour, where it has one, the setting allows it
/// and it fits the look, and else the fallback.
pub fn takes(
    setting: SystemColours,
    look: DrawnFor,
    given: Option<SystemColour>,
    fallback: Option<Rgb>,
) -> (r: Option<Rgb>)
    ensures
        r == spec_takes(setting, look, given, fallback),
        setting is Off ==> r == fallback,
        given is None ==> r == fallback,
        given matches Some(g) ==> g.of_contrast_theme && !(look.high_contrast
            && look.contrast_theme) ==> r == fallback,
        given matches Some(g) ==> !g.of_contrast_theme && look.high_contrast
            && !look.accent_there_too ==> r == fallback,
        given matches Some(g) ==> !(setting is Off) && g.of_contrast_theme && look.high_contrast
            && look.contrast_theme ==> r == Some(g.colour),
        given matches Some(g) ==> !(setting is Off) && !g.of_contrast_theme && (!look.high_contrast
            || look.accent_there_too) ==> r == Some(g.colour),
{
    if let Some(of_system) = given {
        let fits = if of_system.of_contrast_theme {
            look.high_contrast && look.contrast_theme
        } else {
            !look.high_contrast || look.accent_there_too
        };
        if fits && !matches!(setting, SystemColours::Off) {
            return Some(of_system.colour);
        }
    }
    fallback
}

/// Decides whether the accent, the focus ring and links take the system's
/// accent colour in a theme that doesn't ask for it: `own` says whether the
/// user chose an accent of their own.
///
/// OW-7: only where the setting wants that of every theme, no colour of the
/// user's own stands against it, and high contrast doesn't.
pub fn gives_accent(setting: SystemColours, look: DrawnFor, own: bool) -> (r: bool)
    ensures
        r <==> setting is Accent && !own && (!look.high_contrast || look.accent_there_too),
        own ==> !r,
        setting is Theme || setting is Off ==> !r,
{
    matches!(setting, SystemColours::Accent) && !own && (!look.high_contrast
        || look.accent_there_too)
}

/// OW-9. One channel of a mix: `percent` parts in 100 of `over`, the rest of
/// `under`, to the nearest whole number, halves up.
pub closed spec fn spec_mixed_channel(over: u8, under: u8, percent: int) -> int {
    (percent * over + (100 - percent) * under + 50) / 100
}

/// OW-9. Whether `r` is `percent` percent of `over` laid on `under`.
pub closed spec fn spec_mixed(over: Rgb, under: Rgb, percent: int, r: Rgb) -> bool {
    &&& r.red == spec_mixed_channel(over.red, under.red, percent)
    &&& r.green == spec_mixed_channel(over.green, under.green, percent)
    &&& r.blue == spec_mixed_channel(over.blue, under.blue, percent)
}

/// One channel of [`mixed`].
#[expect(clippy::cast_possible_truncation, reason = "a mean of two bytes is one")]
fn mixed_channel(over: u8, under: u8, percent: u8) -> (r: u8)
    requires
        percent <= 100,
    ensures
        r == spec_mixed_channel(over, under, percent as int),
        percent == 0 ==> r == under,
        percent == 100 ==> r == over,
        over <= under ==> over <= r <= under,
        under <= over ==> under <= r <= over,
{
    proof {
        assert(percent * over + (100 - percent) * under <= 25_500) by (nonlinear_arith)
            requires
                0 <= percent <= 100,
                0 <= over <= 255,
                0 <= under <= 255,
        ;
        assert(percent * over <= 25_500 && (100 - percent) * under <= 25_500) by (nonlinear_arith)
            requires
                0 <= percent <= 100,
                0 <= over <= 255,
                0 <= under <= 255,
        ;
        if over <= under {
            assert(100 * over <= percent * over + (100 - percent) * under <= 100 * under)
                by (nonlinear_arith)
                requires
                    0 <= percent <= 100,
                    over <= under,
            ;
        } else {
            assert(100 * under <= percent * over + (100 - percent) * under <= 100 * over)
                by (nonlinear_arith)
                requires
                    0 <= percent <= 100,
                    under <= over,
            ;
        }
    }
    let part = u32::from(percent);
    let sum: u32 = part * u32::from(over) + (100 - part) * u32::from(under);
    ((sum + 50) / 100) as u8
}

/// The colour that `mix(<over>, <under>, <percent>%)` is in a theme: `percent`
/// percent of `over` laid on `under`. More than 100 counts as 100.
///
/// OW-9: no percent is the one below, 100 the one above, and every channel
/// lies between the two.
pub fn mixed(over: Rgb, under: Rgb, percent: u8) -> (r: Rgb)
    ensures
        percent <= 100 ==> spec_mixed(over, under, percent as int, r),
        percent >= 100 ==> r == over,
        percent == 0 ==> r == under,
{
    let percent = if percent > 100 {
        100
    } else {
        percent
    };
    Rgb {
        red: mixed_channel(over.red, under.red, percent),
        green: mixed_channel(over.green, under.green, percent),
        blue: mixed_channel(over.blue, under.blue, percent),
    }
}

/// OW-9. In values: a hairline of 6 percent black on white, and one of 8
/// percent white on a dark grey.
pub proof fn lemma_ow9_in_values()
    ensures
        spec_mixed_channel(0, 255, 6) == 240,
        spec_mixed_channel(255, 32, 8) == 50,
        spec_mixed_channel(10, 20, 50) == 15,
        spec_mixed_channel(10, 21, 50) == 16,
{
}

} // verus!
