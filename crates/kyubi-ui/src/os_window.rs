// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the operating system says of a window's looks, which GPUI 0.3.0 does
//! not report: whether it wants see-through windows, which effects it can
//! draw, and the user's accent colour
//! ([D884, D1001](../../../docs/architecture.md#decision-records)).
//!
//! The application asks the system and hands the answer over here, as it does
//! for high contrast (`os_contrast`). Until anything was handed over, as in a
//! view test, the system can draw nothing behind a window and has no accent
//! colour.

use gpui::{App, Global};
use kyubi_core::rich_text::Rgb;
use kyubi_core::see_through::{Can, Transparency};

/// Asks the operating system.
pub type Ask = fn() -> SystemWindow;

/// What the system says.
#[derive(Clone, Copy)]
pub struct SystemWindow {
    /// Its own transparency setting.
    pub transparency: Transparency,
    /// The effects it can draw.
    pub can: Can,
    /// The user's accent colour.
    pub accent: Option<Rgb>,
}

impl Default for SystemWindow {
    fn default() -> Self {
        Self {
            transparency: Transparency::Unknown,
            can: Can {
                wallpaper: false,
                blur: false,
            },
            accent: None,
        }
    }
}

impl SystemWindow {
    /// The answer as plain values, to compare two.
    fn values(self) -> (u8, bool, bool, Option<(u8, u8, u8)>) {
        let transparency = match self.transparency {
            Transparency::On => 0,
            Transparency::Off => 1,
            Transparency::Unknown => 2,
        };
        let accent = self.accent.map(|c| (c.red, c.green, c.blue));
        (transparency, self.can.wallpaper, self.can.blur, accent)
    }
}

/// The last answer.
#[derive(Default)]
pub(crate) struct Asked {
    now: SystemWindow,
    ask: Option<Ask>,
}

impl Global for Asked {}

/// Takes the system's answer from `ask`, now and whenever a window becomes
/// active or turns light or dark.
pub fn ask_with(ask: Ask, cx: &mut App) {
    cx.set_global(Asked {
        now: ask(),
        ask: Some(ask),
    });
}

/// Takes an answer the system gave by itself.
pub fn report(now: SystemWindow, cx: &mut App) {
    let ask = cx.try_global::<Asked>().and_then(|s| s.ask);
    if self::now(cx).values() != now.values() {
        cx.set_global(Asked { now, ask });
    }
}

/// Asks again, where the system does not tell of a change.
pub(crate) fn refresh(cx: &mut App) {
    if let Some(ask) = cx.try_global::<Asked>().and_then(|s| s.ask) {
        report(ask(), cx);
    }
}

/// The last answer.
pub(crate) fn now(cx: &App) -> SystemWindow {
    cx.try_global::<Asked>()
        .map_or_else(SystemWindow::default, |s| s.now)
}
