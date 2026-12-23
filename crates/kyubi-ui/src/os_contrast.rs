// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the operating system says of high contrast, which GPUI 0.3.0 does
//! not read ([D401](../../../docs/architecture.md#decision-records)).
//!
//! The application asks the system and hands the answer over here; every
//! workspace draws again when it changes, and the core decides what it means
//! (`kyubi_core::appearance::use_high_contrast`). Windows and macOS are asked
//! again whenever a window becomes active or turns light or dark, since
//! someone who changes the setting usually comes back from another window. The
//! Linux portal tells of each change itself. Until anything was handed over,
//! as in a view test, the system cannot say.

use gpui::{App, Global};
use kyubi_core::appearance::OsContrast;

/// Asks the operating system.
pub type Ask = fn() -> OsContrast;

/// The last answer.
pub(crate) struct SystemContrast {
    now: OsContrast,
    ask: Option<Ask>,
}

impl Global for SystemContrast {}

/// Takes the system's answer from `ask`, now and whenever a window becomes
/// active or turns light or dark.
pub fn ask_with(ask: Ask, cx: &mut App) {
    cx.set_global(SystemContrast {
        now: ask(),
        ask: Some(ask),
    });
}

/// Takes an answer the system gave by itself.
pub fn report(now: OsContrast, cx: &mut App) {
    let ask = cx.try_global::<SystemContrast>().and_then(|s| s.ask);
    if self::now(cx) != now {
        cx.set_global(SystemContrast { now, ask });
    }
}

/// Asks again, where the system does not tell of a change.
pub(crate) fn refresh(cx: &mut App) {
    if let Some(ask) = cx.try_global::<SystemContrast>().and_then(|s| s.ask) {
        report(ask(), cx);
    }
}

/// The last answer.
pub(crate) fn now(cx: &App) -> OsContrast {
    cx.try_global::<SystemContrast>()
        .map_or(OsContrast::Unknown, |s| s.now)
}
