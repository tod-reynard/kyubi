// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Appearance resolution: which theme mode kyubi shows, from the
//! `appearance.colours.mode` setting and the appearance the operating system reports;
//! whether it uses the high-contrast themes, from the `appearance.colours.contrast`
//! setting and what the operating system says of contrast; how the row the
//! keys are on and a focused text field are marked; and the next interface
//! zoom, from the zoom in force and a step.
//!
//! Component 12 of [verification.md](../../../docs/verification.md),
//! properties AP-1 and AP-2. The shell converts GPUI's window appearance into
//! [`OsAppearance`], calls [`resolve`] and applies the answer to the theme.
//! Properties AP-3 to AP-6 (D401): it converts the operating system's
//! high-contrast setting into [`OsContrast`], a failed read included, and
//! calls [`use_high_contrast`]. Properties AP-7 to AP-9 (D495): it asks
//! [`row_mark`] for each row of a list whose selection the keys move, and
//! [`field_outlined`] for the text field that has the focus.
//!
//! Component 74, properties ZM-1 to ZM-6 (D170): the next zoom,
//! [`zoom_after`]. Component 220, properties ZW-1 to ZW-6 (D1311): where it is
//! saved. The shell reads `appearance.size.zoom`, finds out which file sets it,
//! calls [`zoom_write`] for a zoom action and carries out the answer.
use vstd::prelude::*;

verus! {

/// AP-1. Mode. `light` and `dark` return themselves whatever the operating
/// system says; `system` returns the operating system's appearance.
pub closed spec fn spec_resolve(mode: AppearanceMode, os: OsAppearance) -> ThemeMode {
    match mode {
        AppearanceMode::Light => ThemeMode::Light,
        AppearanceMode::Dark => ThemeMode::Dark,
        AppearanceMode::System => match os {
            OsAppearance::Light => ThemeMode::Light,
            OsAppearance::Dark => ThemeMode::Dark,
        },
    }
}

/// The `appearance.colours.mode` setting.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AppearanceMode {
    /// Follow the operating system's appearance.
    System,
    /// Light, whatever the operating system says.
    Light,
    /// Dark, whatever the operating system says.
    Dark,
}

/// The appearance the operating system reports for a window.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OsAppearance {
    /// A light appearance.
    Light,
    /// A dark appearance.
    Dark,
}

/// The theme mode kyubi shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    /// The light theme.
    Light,
    /// The dark theme.
    Dark,
}

/// Decides the theme mode from the setting and the operating system's
/// appearance.
///
/// AP-1: `Light` and `Dark` return themselves whatever `os` is, and `System`
/// returns `os`. AP-2: the function has no precondition and never panics.
pub fn resolve(mode: AppearanceMode, os: OsAppearance) -> (r: ThemeMode)
    ensures
        r == spec_resolve(mode, os),
        // AP-1, the forced modes.
        mode is Light ==> r is Light,
        mode is Dark ==> r is Dark,
        // AP-1, following the operating system.
        mode is System && os is Light ==> r is Light,
        mode is System && os is Dark ==> r is Dark,
{
    match mode {
        AppearanceMode::Light => ThemeMode::Light,
        AppearanceMode::Dark => ThemeMode::Dark,
        AppearanceMode::System => match os {
            OsAppearance::Light => ThemeMode::Light,
            OsAppearance::Dark => ThemeMode::Dark,
        },
    }
}

/// AP-1. A forced mode decides alone: the result is the same for every
/// operating-system appearance, and it is the mode asked for.
pub proof fn lemma_ap1_forced_mode_ignores_os(
    mode: AppearanceMode,
    a: OsAppearance,
    b: OsAppearance,
)
    requires
        !(mode is System),
    ensures
        spec_resolve(mode, a) == spec_resolve(mode, b),
        mode is Light ==> spec_resolve(mode, a) is Light,
        mode is Dark ==> spec_resolve(mode, a) is Dark,
{
}

/// AP-1. `system` returns the operating system's appearance.
pub proof fn lemma_ap1_system_follows_os(os: OsAppearance)
    ensures
        os is Light ==> spec_resolve(AppearanceMode::System, os) is Light,
        os is Dark ==> spec_resolve(AppearanceMode::System, os) is Dark,
{
}

/// AP-3, AP-4. When the high-contrast themes are used: the setting asks for
/// high contrast, or it follows the operating system and the operating system
/// reports that high contrast is wanted.
pub closed spec fn spec_use_high_contrast(contrast: ContrastSetting, os: OsContrast) -> bool {
    contrast is High || (contrast is System && os is High)
}

/// The `appearance.colours.contrast` setting.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ContrastSetting {
    /// Follow the operating system's high-contrast setting.
    System,
    /// Normal contrast, whatever the operating system says.
    Normal,
    /// High contrast, whatever the operating system says.
    High,
}

/// What the operating system says of high contrast.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OsContrast {
    /// It reports that high contrast is wanted.
    High,
    /// It reports that high contrast is not wanted.
    Normal,
    /// It cannot say: there is nothing to ask, or asking failed.
    Unknown,
}

/// Decides whether the high-contrast themes are used, from the setting and
/// what the operating system says.
///
/// AP-3: `Normal` answers no and `High` yes, whatever `os` is. AP-4: `System`
/// answers yes exactly when `os` is `High`, so no for `Normal` and for
/// `Unknown`. AP-5: light or dark is no input here, and contrast is none of
/// [`resolve`]. AP-6: the function has no precondition and never panics.
pub fn use_high_contrast(contrast: ContrastSetting, os: OsContrast) -> (high: bool)
    ensures
        high == spec_use_high_contrast(contrast, os),
        // AP-3, the forced contrasts.
        contrast is Normal ==> !high,
        contrast is High ==> high,
        // AP-4, following the operating system.
        contrast is System && os is High ==> high,
        contrast is System && os is Normal ==> !high,
        contrast is System && os is Unknown ==> !high,
{
    match contrast {
        ContrastSetting::Normal => false,
        ContrastSetting::High => true,
        ContrastSetting::System => match os {
            OsContrast::High => true,
            OsContrast::Normal | OsContrast::Unknown => false,
        },
    }
}

/// What an input came from: the last one of all, or the one that put the
/// focus where it is (D495).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LastInput {
    /// A key.
    Key,
    /// The mouse, pressed or moved, a touch, or nothing yet.
    Pointer,
}

/// How a list's row shows that the keys are on it (D495).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RowMark {
    /// Not at all.
    None,
    /// By a small wedge at its left edge.
    Wedge,
    /// By an outline around it, in a high-contrast theme.
    Outline,
}

/// Decides how a row shows that the keys are on it: `list_focused` says
/// whether its list has the focus, `selected` whether it is the row the
/// list's selection is on, `last_input` what was used last in the window,
/// and `high_contrast` whether the theme is a high-contrast one.
///
/// AP-7: only the selected row of the list with the focus has a mark. It is
/// the outline in a high-contrast theme, whatever was used last. In any
/// other theme it is the wedge while a key was used last, and there is none
/// after the mouse. AP-9: the function has no precondition and never panics.
pub fn row_mark(
    list_focused: bool,
    selected: bool,
    last_input: LastInput,
    high_contrast: bool,
) -> (mark: RowMark)
    ensures
        mark is Outline <==> list_focused && selected && high_contrast,
        mark is Wedge <==> list_focused && selected && !high_contrast && last_input is Key,
        // AP-7 again, by what was used last and the theme.
        !list_focused ==> mark is None,
        !selected ==> mark is None,
        list_focused && selected ==> mark == match (last_input, high_contrast) {
            (LastInput::Key, false) => RowMark::Wedge,
            (LastInput::Key, true) => RowMark::Outline,
            (LastInput::Pointer, false) => RowMark::None,
            (LastInput::Pointer, true) => RowMark::Outline,
        },
{
    if !list_focused || !selected {
        RowMark::None
    } else if high_contrast {
        RowMark::Outline
    } else {
        match last_input {
            LastInput::Key => RowMark::Wedge,
            LastInput::Pointer => RowMark::None,
        }
    }
}

/// Decides whether the text field that has the focus has an outline:
/// `came_by` is what put the focus there, not what was used last, and
/// `high_contrast` whether the theme is a high-contrast one.
///
/// AP-8: it has one where a key put the focus there, and in a high-contrast
/// theme always. AP-9: the function has no precondition and never panics.
pub fn field_outlined(came_by: LastInput, high_contrast: bool) -> (outlined: bool)
    ensures
        !outlined <==> came_by is Pointer && !high_contrast,
        // AP-8 again, by the input and the theme.
        came_by is Key && !high_contrast ==> outlined,
        came_by is Key && high_contrast ==> outlined,
        came_by is Pointer && high_contrast ==> outlined,
        came_by is Pointer && !high_contrast ==> !outlined,
{
    high_contrast || matches!(came_by, LastInput::Key)
}

/// ZM-1. The zoom levels, in percent: 50, 60, 70, 80, 90, 100, 110, 125, 150,
/// 175, 200, 250 and 300, and nothing else.
pub closed spec fn spec_is_zoom_level(zoom: u32) -> bool {
    ||| zoom == 50
    ||| zoom == 60
    ||| zoom == 70
    ||| zoom == 80
    ||| zoom == 90
    ||| zoom == 100
    ||| zoom == 110
    ||| zoom == 125
    ||| zoom == 150
    ||| zoom == 175
    ||| zoom == 200
    ||| zoom == 250
    ||| zoom == 300
}

/// The least interface zoom, in percent: the lower bound of the
/// `appearance.size.zoom` setting and the lowest level.
pub const ZOOM_MIN: u32 = 50;

/// The greatest interface zoom, in percent: the upper bound of the
/// `appearance.size.zoom` setting and the highest level.
pub const ZOOM_MAX: u32 = 300;

/// The interface zoom where nothing sets one, in percent, and the answer of
/// [`ZoomStep::Reset`].
pub const ZOOM_DEFAULT: u32 = 100;

/// A change of the interface zoom, one for each zoom action.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ZoomStep {
    /// To the nearest level above, `app::ZoomIn`.
    In,
    /// To the nearest level below, `app::ZoomOut`.
    Out,
    /// To the default, `app::ResetZoom`.
    Reset,
}

/// Decides the interface zoom a zoom action sets, in percent, from the zoom in
/// force.
///
/// ZM-1: the answer is a level, so it lies in the setting's bounds. ZM-2: `In`
/// answers the least level above `current`, and 300 where there is none. ZM-3:
/// `Out` answers the greatest level below `current`, and 50 where there is
/// none. ZM-4: `Reset` answers 100. ZM-5: the answer is `current` exactly at
/// the end the step goes towards, or for a `Reset` of 100. ZM-6: the function
/// has no precondition and never panics.
pub fn zoom_after(current: u32, step: ZoomStep) -> (r: u32)
    ensures
        spec_is_zoom_level(r),
        // ZM-1, the setting's bounds.
        ZOOM_MIN <= r <= ZOOM_MAX,
        // ZM-2, by the neighbouring level.
        step is In && current < ZOOM_MAX ==> r > current,
        step is In ==> forall|level: u32|
            (#[trigger] spec_is_zoom_level(level)) && level > current ==> r <= level,
        step is In && current >= ZOOM_MAX ==> r == ZOOM_MAX,
        // ZM-3, by the neighbouring level.
        step is Out && current > ZOOM_MIN ==> r < current,
        step is Out ==> forall|level: u32|
            (#[trigger] spec_is_zoom_level(level)) && level < current ==> r >= level,
        step is Out && current <= ZOOM_MIN ==> r == ZOOM_MIN,
        // ZM-4.
        step is Reset ==> r == ZOOM_DEFAULT,
        // ZM-2 again, in values, for every zoom.
        step is In && current < 50 ==> r == 50,
        step is In && 50 <= current < 60 ==> r == 60,
        step is In && 60 <= current < 70 ==> r == 70,
        step is In && 70 <= current < 80 ==> r == 80,
        step is In && 80 <= current < 90 ==> r == 90,
        step is In && 90 <= current < 100 ==> r == 100,
        step is In && 100 <= current < 110 ==> r == 110,
        step is In && 110 <= current < 125 ==> r == 125,
        step is In && 125 <= current < 150 ==> r == 150,
        step is In && 150 <= current < 175 ==> r == 175,
        step is In && 175 <= current < 200 ==> r == 200,
        step is In && 200 <= current < 250 ==> r == 250,
        step is In && 250 <= current < 300 ==> r == 300,
        step is In && current >= 300 ==> r == 300,
        // ZM-3 again, in values, for every zoom.
        step is Out && current <= 50 ==> r == 50,
        step is Out && 50 < current <= 60 ==> r == 50,
        step is Out && 60 < current <= 70 ==> r == 60,
        step is Out && 70 < current <= 80 ==> r == 70,
        step is Out && 80 < current <= 90 ==> r == 80,
        step is Out && 90 < current <= 100 ==> r == 90,
        step is Out && 100 < current <= 110 ==> r == 100,
        step is Out && 110 < current <= 125 ==> r == 110,
        step is Out && 125 < current <= 150 ==> r == 125,
        step is Out && 150 < current <= 175 ==> r == 150,
        step is Out && 175 < current <= 200 ==> r == 175,
        step is Out && 200 < current <= 250 ==> r == 200,
        step is Out && 250 < current <= 300 ==> r == 250,
        step is Out && current > 300 ==> r == 300,
        // ZM-4 again, in values.
        step is Reset ==> r == 100,
        // ZM-5, what the shell reads as "already at the end".
        r == current <==> {
            ||| step is In && current == 300
            ||| step is Out && current == 50
            ||| step is Reset && current == 100
        },
{
    match step {
        ZoomStep::In => {
            if current < ZOOM_MIN {
                ZOOM_MIN
            } else if current < 60 {
                60
            } else if current < 70 {
                70
            } else if current < 80 {
                80
            } else if current < 90 {
                90
            } else if current < 100 {
                100
            } else if current < 110 {
                110
            } else if current < 125 {
                125
            } else if current < 150 {
                150
            } else if current < 175 {
                175
            } else if current < 200 {
                200
            } else if current < 250 {
                250
            } else {
                ZOOM_MAX
            }
        },
        ZoomStep::Out => {
            if current > ZOOM_MAX {
                ZOOM_MAX
            } else if current > 250 {
                250
            } else if current > 200 {
                200
            } else if current > 175 {
                175
            } else if current > 150 {
                150
            } else if current > 125 {
                125
            } else if current > 110 {
                110
            } else if current > 100 {
                100
            } else if current > 90 {
                90
            } else if current > 80 {
                80
            } else if current > 70 {
                70
            } else if current > 60 {
                60
            } else {
                ZOOM_MIN
            }
        },
        ZoomStep::Reset => ZOOM_DEFAULT,
    }
}

/// What a zoom action writes into the settings.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ZoomWrite {
    /// Nothing: the zoom stays as it is.
    Nothing,
    /// This zoom, in percent, into the file of the profile that sets the one in
    /// force.
    InProfile(u32),
    /// This zoom, in percent, into the application's file.
    InApplication(u32),
    /// The zoom is taken out of the file of the profile that sets the one in
    /// force, so that what is beneath it holds again.
    TakeAway,
}

/// ZW-1. The zoom that a step leads to, in percent: the next level above or
/// below, staying at 300 and at 50, or 100.
pub closed spec fn spec_zoom_next(now: u32, step: ZoomStep) -> u32 {
    match step {
        ZoomStep::In => if now < 50 {
            50
        } else if now < 60 {
            60
        } else if now < 70 {
            70
        } else if now < 80 {
            80
        } else if now < 90 {
            90
        } else if now < 100 {
            100
        } else if now < 110 {
            110
        } else if now < 125 {
            125
        } else if now < 150 {
            150
        } else if now < 175 {
            175
        } else if now < 200 {
            200
        } else if now < 250 {
            250
        } else {
            300
        },
        ZoomStep::Out => if now > 300 {
            300
        } else if now > 250 {
            250
        } else if now > 200 {
            200
        } else if now > 175 {
            175
        } else if now > 150 {
            150
        } else if now > 125 {
            125
        } else if now > 110 {
            110
        } else if now > 100 {
            100
        } else if now > 90 {
            90
        } else if now > 80 {
            80
        } else if now > 70 {
            70
        } else if now > 60 {
            60
        } else {
            50
        },
        ZoomStep::Reset => 100,
    }
}

/// ZW-2 to ZW-4. What a zoom action writes.
pub closed spec fn spec_zoom_write(step: ZoomStep, now: u32, own: bool) -> ZoomWrite {
    let next = spec_zoom_next(now, step);
    if step is Reset && own {
        ZoomWrite::TakeAway
    } else if next == now {
        ZoomWrite::Nothing
    } else if own {
        ZoomWrite::InProfile(next)
    } else {
        ZoomWrite::InApplication(next)
    }
}

/// ZW-1. The zoom that `write` leaves where `now` was, of a write that takes
/// none away.
pub open spec fn spec_zoom_then(write: ZoomWrite, now: u32) -> u32 {
    match write {
        ZoomWrite::InProfile(zoom) => zoom,
        ZoomWrite::InApplication(zoom) => zoom,
        ZoomWrite::Nothing => now,
        ZoomWrite::TakeAway => now,
    }
}

/// ZW-6. The zoom in force after so many resets in a row. `profiles` are the
/// zooms that the window's profile and those it extends set, the last one in
/// force, and `application` is the one where no profile sets any.
pub open spec fn spec_resets(profiles: Seq<u32>, application: u32, presses: nat) -> u32
    decreases presses,
{
    let own = profiles.len() > 0;
    let now = if own {
        profiles.last()
    } else {
        application
    };
    if presses == 0 {
        now
    } else {
        let left = (presses - 1) as nat;
        match spec_zoom_write(ZoomStep::Reset, now, own) {
            ZoomWrite::Nothing => spec_resets(profiles, application, left),
            ZoomWrite::InProfile(zoom) => spec_resets(
                profiles.drop_last().push(zoom),
                application,
                left,
            ),
            ZoomWrite::InApplication(zoom) => spec_resets(profiles, zoom, left),
            ZoomWrite::TakeAway => spec_resets(profiles.drop_last(), application, left),
        }
    }
}

/// Decides what a zoom action writes into the settings, and into which file.
/// `now` is the zoom in force, and `own` whether a profile sets it: the
/// window's, or one that it extends.
///
/// ZW-1: a step leads to the next level, and a reset to 100 where no profile
/// sets the zoom. ZW-2: a zoom goes into the profile's file exactly where a
/// profile sets the one in force, and else into the application's. ZW-3:
/// nothing is written exactly where the zoom is at the end of the levels, or
/// at 100 for a reset where no profile sets it. ZW-4: a reset takes the
/// profile's zoom away exactly where a profile sets it, whatever it is. ZW-5:
/// the function has no precondition and never panics.
pub fn zoom_write(step: ZoomStep, now: u32, own: bool) -> (r: ZoomWrite)
    ensures
        r == spec_zoom_write(step, now, own),
        // ZW-1, by the neighbouring level.
        !(step is Reset) ==> spec_is_zoom_level(spec_zoom_then(r, now)),
        step is In && now < 300 ==> spec_zoom_then(r, now) > now,
        step is In ==> forall|level: u32|
            (#[trigger] spec_is_zoom_level(level)) && level > now ==> spec_zoom_then(r, now)
                <= level,
        step is In && now >= 300 ==> spec_zoom_then(r, now) == 300,
        step is Out && now > 50 ==> spec_zoom_then(r, now) < now,
        step is Out ==> forall|level: u32|
            (#[trigger] spec_is_zoom_level(level)) && level < now ==> spec_zoom_then(r, now)
                >= level,
        step is Out && now <= 50 ==> spec_zoom_then(r, now) == 50,
        step is Reset && !own ==> spec_zoom_then(r, now) == 100,
        // ZW-2.
        r is InProfile ==> own,
        r is InApplication ==> !own,
        // ZW-3.
        r is Nothing <==> {
            ||| step is In && now == 300
            ||| step is Out && now == 50
            ||| step is Reset && now == 100 && !own
        },
        // ZW-4.
        r is TakeAway <==> step is Reset && own,
{
    let next = zoom_after(now, step);
    match step {
        ZoomStep::Reset if own => ZoomWrite::TakeAway,
        _ if next == now => ZoomWrite::Nothing,
        _ if own => ZoomWrite::InProfile(next),
        _ => ZoomWrite::InApplication(next),
    }
}

/// ZW-6. Each reset takes one profile's zoom away, so that the one beneath it
/// shows; the one after the last of them leaves 100, and so does any further.
pub proof fn lemma_zw6_resets_end_at_100(profiles: Seq<u32>, application: u32, presses: nat)
    ensures
        presses < profiles.len() ==> spec_resets(profiles, application, presses)
            == profiles[profiles.len() - 1 - presses],
        presses == profiles.len() ==> spec_resets(profiles, application, presses) == application,
        presses > profiles.len() ==> spec_resets(profiles, application, presses) == 100,
    decreases presses,
{
    if presses > 0 {
        let left = (presses - 1) as nat;
        if profiles.len() > 0 {
            lemma_zw6_resets_end_at_100(profiles.drop_last(), application, left);
        } else {
            lemma_zw6_resets_end_at_100(profiles, 100, left);
        }
    }
}

/// ZW-1 to ZW-4 in values. Where no profile sets a zoom, 110 to 125 and back
/// is written into the application's file, and a reset writes 100 there. Where
/// one sets it, 125 is written into the profile, and a reset takes it away, a
/// zoom of 100 too.
pub proof fn lemma_zw_writes_in_values()
    ensures
        spec_zoom_write(ZoomStep::In, 110, false) == ZoomWrite::InApplication(125),
        spec_zoom_write(ZoomStep::Out, 125, false) == ZoomWrite::InApplication(110),
        spec_zoom_write(ZoomStep::Out, 105, false) == ZoomWrite::InApplication(100),
        spec_zoom_write(ZoomStep::In, 400, false) == ZoomWrite::InApplication(300),
        spec_zoom_write(ZoomStep::Out, 50, false) == ZoomWrite::Nothing,
        spec_zoom_write(ZoomStep::Reset, 110, false) == ZoomWrite::InApplication(100),
        spec_zoom_write(ZoomStep::Reset, 100, false) == ZoomWrite::Nothing,
        spec_zoom_write(ZoomStep::In, 110, true) == ZoomWrite::InProfile(125),
        spec_zoom_write(ZoomStep::Out, 110, true) == ZoomWrite::InProfile(100),
        spec_zoom_write(ZoomStep::In, 300, true) == ZoomWrite::Nothing,
        spec_zoom_write(ZoomStep::Reset, 110, true) == ZoomWrite::TakeAway,
        spec_zoom_write(ZoomStep::Reset, 100, true) == ZoomWrite::TakeAway,
{
}

} // verus!
