// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What became of having the system open links with Kyubi (`links.system`,
//! [D712](../../../docs/architecture.md#decision-records)), for the settings
//! editor to say.
//!
//! The application writes the system's entries, by the core's answers
//! (`kyubi_core::link_registration`), and hands over what came of it here.
//! Until it has, as in a view test, nothing is said.

use gpui::{App, Global};

/// The settings, each with what became of it.
pub const MATRIX: &str = "general.outside_links.matrix";
/// The setting for the links to Kyubi itself.
pub const KYUBI: &str = "general.outside_links.kyubi";

/// What became of one kind of link.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LinkType {
    /// Its setting is off, and nothing is registered.
    #[default]
    Off,
    /// The system opens such links with Kyubi, as far as it says.
    Opens,
    /// Another program opens them, or is named for them.
    Another,
    /// The file that says what opens them is not the user's to have changed.
    SystemDecides,
    /// The program's path cannot be written as a command.
    NoCommand,
    /// This Kyubi has a data directory of its own, which no link names.
    NoPart,
    /// An entry could not be written or removed.
    Failed,
    /// Kyubi cannot do it on this system yet.
    Unavailable,
}

impl LinkType {
    /// Its name in log lines.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Opens => "opens",
            Self::Another => "another",
            Self::SystemDecides => "system_decides",
            Self::NoCommand => "no_command",
            Self::NoPart => "no_part",
            Self::Failed => "failed",
            Self::Unavailable => "unavailable",
        }
    }

    /// What the settings say, where there is something to say.
    const fn says(self, matrix: bool) -> Option<&'static str> {
        match self {
            Self::Off | Self::Opens => None,
            Self::Another if cfg!(windows) => Some(
                "Another program opens these links now. To choose Kyubi, open the system's \
                 settings under Apps, Default apps",
            ),
            Self::Another if matrix => Some(
                "Another program is named for these links, so Kyubi left them alone. To choose \
                 Kyubi, run: xdg-mime default kyubi-links.desktop x-scheme-handler/matrix",
            ),
            Self::Another => Some(
                "Another program is named for these links, so Kyubi left them alone. To choose \
                 Kyubi, run: xdg-mime default kyubi-links.desktop x-scheme-handler/kyubi",
            ),
            Self::SystemDecides => Some(
                "The file that says which program opens these links is not a plain file of \
                 yours, so Kyubi left it alone and the system decides",
            ),
            Self::NoCommand => Some(
                "The system cannot start Kyubi from the folder it is in, because of a \
                 character in the folder's name",
            ),
            Self::NoPart => Some(
                "This Kyubi was started with a data folder of its own, so the system is told \
                 nothing",
            ),
            Self::Failed => Some("The system's entry could not be changed"),
            Self::Unavailable => Some("Not available on this system yet"),
        }
    }
}

/// What became of both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkTypes {
    /// `matrix:` links.
    pub matrix: LinkType,
    /// `kyubi:` links.
    pub kyubi: LinkType,
}

impl Global for LinkTypes {}

/// Takes what became of the two. The windows draw again.
pub fn report(now: LinkTypes, cx: &mut App) {
    if cx.try_global::<LinkTypes>() != Some(&now) {
        cx.set_global(now);
        cx.refresh_windows();
    }
}

/// What the settings editor says about each setting there is something to
/// say about, by its key.
pub(crate) fn notes(cx: &App) -> Vec<(&'static str, &'static str)> {
    let now = cx.try_global::<LinkTypes>().copied().unwrap_or_default();
    let said = [
        (MATRIX, now.matrix.says(true)),
        (KYUBI, now.kyubi.says(false)),
    ];
    said.into_iter()
        .filter_map(|(key, says)| Some((key, says?)))
        .collect()
}
