// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Appearance resolution: which theme mode kyubi shows, from the
//! `appearance.mode` setting and the appearance the operating system reports.
//!
//! Component 12 of [verification.md](../../../docs/verification.md),
//! properties AP-1 and AP-2. The shell converts GPUI's window appearance into
//! [`OsAppearance`], calls [`resolve`] and applies the answer to the theme.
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

} // verus!
