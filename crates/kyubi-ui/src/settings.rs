// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The settings store as the UI holds it: one per process, loaded by
//! `kyubi` at startup with the command line's `--set` values in it
//! ([configuration.md](../../docs/configuration.md#as-built-in-kyubi-settings)).
//! Views read a context's values through it and write through
//! `Settings::write`; nothing else keeps a copy of a setting.

use kyubi_settings::store::Settings;

/// The process's settings store, as a GPUI global.
pub struct SettingsGlobal(pub Settings);

impl gpui::Global for SettingsGlobal {}
