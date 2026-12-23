// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Appearance resolution: which theme mode kyubi shows, from the
//! `appearance.mode` setting and the appearance the operating system reports;
//! whether it uses the high-contrast themes, from the `appearance.contrast`
//! setting and what the operating system says of contrast; and the next
//! interface zoom, from the zoom in force and a step.
//!
//! Component 12 of [verification.md](../../../docs/verification.md),
//! properties AP-1 and AP-2. The shell converts GPUI's window appearance into
//! [`OsAppearance`], calls [`resolve`] and applies the answer to the theme.
//! Properties AP-3 to AP-6 (D401): it converts the operating system's
//! high-contrast setting into [`OsContrast`], a failed read included, and
//! calls [`use_high_contrast`].
//!
//! Component 74, properties ZM-1 to ZM-6 (D170). The shell reads
//! `appearance.zoom`, calls [`zoom_after`] for a zoom action and writes the
//! answer to the profile's settings file.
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

/// The `appearance.mode` setting.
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

/// The `appearance.contrast` setting.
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
/// `appearance.zoom` setting and the lowest level.
pub const ZOOM_MIN: u32 = 50;

/// The greatest interface zoom, in percent: the upper bound of the
/// `appearance.zoom` setting and the highest level.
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

} // verus!
