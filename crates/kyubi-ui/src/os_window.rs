// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the operating system says of looks, which GPUI 0.3.0 does not
//! report: whether it wants see-through windows and which effects it can
//! draw, the user's accent colour
//! ([D884, D1001](../../../docs/architecture.md#decision-records)), and
//! whether it wants less motion, larger text, more than colour to tell
//! things apart, and which fonts it uses itself
//! ([D1220](../../../docs/architecture.md#decision-records)).
//!
//! The application asks the system and hands the answer over here, as it does
//! for high contrast (`os_contrast`). Until anything was handed over, as in a
//! view test, the system can draw nothing behind a window and says nothing of
//! the rest.

use std::collections::BTreeMap;

use gpui::{App, Global, SharedString};
use kyubi_core::rich_text::Rgb;
use kyubi_core::see_through::{Can, Transparency};
use kyubi_core::system_looks::{Desktop, Says, SystemColour};
use kyubi_settings::theme::Role;

/// Asks the operating system.
pub type Ask = fn() -> SystemWindow;

/// What the system says.
#[derive(Clone, PartialEq, Eq)]
pub struct SystemWindow {
    /// Its own transparency setting.
    pub transparency: Transparency,
    /// The effects it can draw.
    pub can: Can,
    /// The user's accent colour.
    pub accent: Option<Rgb>,
    /// The colours of its own look in its light form and in its dark one, as
    /// far as it says them (D1221).
    pub colours: [BTreeMap<Role, SystemColour>; 2],
    /// Whether nothing is to move by itself.
    pub less_motion: Says,
    /// Whether nothing is to be told by colour alone.
    pub without_colour: Says,
    /// How large text is wanted, in percent, where the system has a setting
    /// for it.
    pub text_size: Option<u32>,
    /// The font of its own interface and the one it uses for code, as its
    /// settings write them: a name, and for some a style and a size after it.
    pub fonts: [Option<SharedString>; 2],
}

impl Default for SystemWindow {
    fn default() -> Self {
        Self {
            transparency: Transparency::Unknown,
            can: Can {
                mica: false,
                blur: false,
                clear: false,
            },
            accent: None,
            colours: [BTreeMap::new(), BTreeMap::new()],
            less_motion: Says::Unknown,
            without_colour: Says::Unknown,
            text_size: None,
            fonts: [None, None],
        }
    }
}

/// The desktop that Kyubi runs on, for what a theme has of its own there
/// (D1221).
pub fn desktop() -> Desktop {
    static FOUND: std::sync::OnceLock<Desktop> = std::sync::OnceLock::new();
    if let Some(pretended) = PRETENDED.get() {
        return pretended;
    }
    *FOUND.get_or_init(|| {
        if cfg!(windows) {
            Desktop::Windows
        } else if cfg!(target_os = "macos") {
            Desktop::MacOs
        } else {
            named(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default())
        }
    })
}

thread_local! {
    /// The desktop of a test, which is the same wherever it runs.
    static PRETENDED: std::cell::Cell<Option<Desktop>> = const {
        std::cell::Cell::new(if cfg!(test) { Some(Desktop::Linux) } else { None })
    };
}

/// Runs a test on `desktop` from now on.
#[cfg(test)]
pub(crate) fn pretend_desktop(desktop: Desktop) {
    PRETENDED.set(Some(desktop));
}

/// The desktop that `XDG_CURRENT_DESKTOP` names, which is a list of names
/// with colons between them, such as `ubuntu:GNOME`.
fn named(names: &str) -> Desktop {
    let named = |name: &str| names.split(':').any(|n| n.eq_ignore_ascii_case(name));
    if named("KDE") {
        Desktop::Kde
    } else if named("GNOME") {
        Desktop::Gnome
    } else {
        Desktop::Linux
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
    if self::now(cx) != now {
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
pub fn now(cx: &App) -> SystemWindow {
    cx.try_global::<Asked>()
        .map_or_else(SystemWindow::default, |s| s.now.clone())
}

/// Has the system ask for less motion, or for none of it, in a test. A test
/// platform doesn't tick, so most tests want each movement over at once.
#[cfg(test)]
pub(crate) fn pretend_less_motion(less: bool, cx: &mut App) {
    let less_motion = if less { Says::Yes } else { Says::No };
    let now = now(cx);
    report(SystemWindow { less_motion, ..now }, cx);
    // For what was drawn before any window takes the answer.
    cx.set_reduce_motion(less);
}

#[cfg(test)]
mod tests {
    use super::{Desktop, named};

    /// Each of a distribution's names for its desktop counts.
    #[test]
    fn a_desktop_is_known_by_its_name() {
        assert!(named("ubuntu:GNOME") == Desktop::Gnome);
        assert!(named("KDE") == Desktop::Kde);
        assert!(named("sway") == Desktop::Linux);
        assert!(named("") == Desktop::Linux);
    }
}
