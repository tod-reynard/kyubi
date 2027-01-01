// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the operating system says of looks and ease of use, and how far it
//! counts: less motion, less transparency, the size of text and the scroll
//! bars; which tables of a theme are for this desktop; which of the system's
//! colours are taken; and which font the system's own is.
//!
//! Component 201 of [verification.md](../../../docs/verification.md),
//! properties OW-1 to OW-8, from D1220 and D1221. The shell asks the system,
//! hands over what it said, and draws by the answers.
use crate::rich_text::Rgb;
use crate::see_through::Transparency;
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

/// OW-2. What counts as the system's word on transparency, and whether a
/// choice of the user's own for what shows through still wins over it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    /// What `see_through` is told that the system says.
    pub transparency: Transparency,
    /// Whether an effect or an opacity of the user's own counts as their own.
    pub own_counts: bool,
}

/// OW-2. What is said of transparency for `less`, the setting for less of it.
pub closed spec fn spec_transparency(less: Follow, os: Transparency) -> Seen {
    match less {
        Follow::System => Seen { transparency: os, own_counts: true },
        Follow::On => Seen { transparency: Transparency::Off, own_counts: false },
        Follow::Off => Seen { transparency: Transparency::On, own_counts: true },
    }
}

/// Decides what counts as the system's word on transparency, from the setting
/// for less of it and what the system says.
///
/// OW-2: following the system changes nothing. Asked for, less transparency
/// is as if the system had its own off, and not even an effect the user chose
/// gets round it. Refused, it is as if the system had its own on.
pub fn transparency(less: Follow, os: Transparency) -> (r: Seen)
    ensures
        r == spec_transparency(less, os),
        less is System ==> r.transparency == os && r.own_counts,
        less is On ==> r.transparency is Off && !r.own_counts,
        less is Off ==> r.transparency is On && r.own_counts,
{
    match less {
        Follow::System => Seen { transparency: os, own_counts: true },
        Follow::On => Seen { transparency: Transparency::Off, own_counts: false },
        Follow::Off => Seen { transparency: Transparency::On, own_counts: true },
    }
}

/// OW-3. The least size anything is drawn at, in percent: that of the setting
/// `appearance.zoom`.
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
/// bounds. Without following the system it is the zoom alone.
pub closed spec fn spec_drawn_size(zoom: u32, text: u32, follow: bool) -> int {
    spec_within(
        if follow {
            (zoom * text + 50) / 100
        } else {
            zoom as int
        },
    )
}

/// Decides the size everything is drawn at, in percent, from the user's zoom,
/// the size of text in the system's settings, both in percent, and whether
/// the second counts.
///
/// OW-3: the two are multiplied and kept from 50 to 300. OW-8: no number is
/// too large for it.
pub fn drawn_size(zoom: u32, text: u32, follow: bool) -> (r: u32)
    ensures
        r == spec_drawn_size(zoom, text, follow),
        SIZE_MIN <= r <= SIZE_MAX,
        SIZE_MIN <= zoom <= SIZE_MAX && (!follow || text == 100) ==> r == zoom,
{
    let size: u64 = if follow {
        assert(zoom * text <= 0xffff_ffff * 0xffff_ffff) by (nonlinear_arith)
            requires
                zoom <= 0xffff_ffff,
                text <= 0xffff_ffff,
        ;
        (zoom as u64 * text as u64 + 50) / 100
    } else {
        zoom as u64
    };
    if size < SIZE_MIN as u64 {
        SIZE_MIN
    } else if size > SIZE_MAX as u64 {
        SIZE_MAX
    } else {
        size as u32
    }
}

/// OW-3. In values: a size that is said twice over, that is rounded, and that
/// runs into each bound.
pub proof fn lemma_ow3_in_values()
    ensures
        spec_drawn_size(100, 150, true) == 150,
        spec_drawn_size(100, 150, false) == 100,
        spec_drawn_size(110, 125, true) == 138,
        spec_drawn_size(90, 115, true) == 104,
        spec_drawn_size(200, 225, true) == 300,
        spec_drawn_size(50, 50, true) == 50,
        spec_drawn_size(50, 200, true) == 100,
{
}

/// OW-3. Neither a greater zoom nor greater text makes anything smaller.
pub proof fn lemma_ow3_more_is_never_less(zoom: u32, more: u32, text: u32, larger: u32)
    requires
        zoom <= more,
        text <= larger,
    ensures
        spec_drawn_size(zoom, text, true) <= spec_drawn_size(more, larger, true),
        spec_drawn_size(zoom, text, false) <= spec_drawn_size(more, larger, false),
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
    /// They show while something scrolls and then go.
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
pub closed spec fn spec_bars_show(setting: ScrollBars, system: BarsShow) -> BarsShow {
    match setting {
        ScrollBars::System => system,
        ScrollBars::Overlay => BarsShow::Scrolling,
        ScrollBars::Always => BarsShow::Always,
    }
}

/// Decides how scroll bars show, from the setting and how the system has them.
///
/// OW-4: only a setting that follows the system looks at the system.
pub fn bars_show(setting: ScrollBars, system: BarsShow) -> (r: BarsShow)
    ensures
        r == spec_bars_show(setting, system),
        setting is System ==> r == system,
        setting is Overlay ==> r is Scrolling,
        setting is Always ==> r is Always,
{
    match setting {
        ScrollBars::System => system,
        ScrollBars::Overlay => BarsShow::Scrolling,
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

/// OW-7. Whether a colour of the system's is taken, where a theme asks for it.
pub closed spec fn spec_takes(
    setting: SystemColours,
    contrast_theme: bool,
    given: Option<SystemColour>,
) -> Option<Rgb> {
    match given {
        Some(of_system) => if setting is Off || (of_system.of_contrast_theme && !contrast_theme) {
            None
        } else {
            Some(of_system.colour)
        },
        None => None,
    }
}

/// Decides the colour a theme gets that asks for one of the system's: `given`
/// is what the system has, and `contrast_theme` whether the colours of a
/// contrast theme count. `None` leaves the theme's own.
///
/// OW-7: the system's very colour, where it has one, the setting allows it,
/// and it is of no contrast theme that the user wants left out.
pub fn takes(setting: SystemColours, contrast_theme: bool, given: Option<SystemColour>) -> (r:
    Option<Rgb>)
    ensures
        r == spec_takes(setting, contrast_theme, given),
        setting is Off ==> r is None,
        given is None ==> r is None,
        r matches Some(colour) ==> given == Some(
            SystemColour { colour, of_contrast_theme: given->0.of_contrast_theme },
        ) && (contrast_theme || !given->0.of_contrast_theme),
        !(setting is Off) && given is Some && (contrast_theme || !given->0.of_contrast_theme)
            ==> r is Some,
{
    match given {
        Some(of_system) => match setting {
            SystemColours::Off => None,
            SystemColours::Theme | SystemColours::Accent => if of_system.of_contrast_theme
                && !contrast_theme {
                None
            } else {
                Some(of_system.colour)
            },
        },
        None => None,
    }
}

} // verus!
