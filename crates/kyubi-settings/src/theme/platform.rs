// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a theme has of its own for some systems (D1221): the tables
//! `[platform.windows]`, `[platform.macos]`, `[platform.gnome]`,
//! `[platform.kde]` and `[platform.linux]`, each with the schemes, the parts
//! and the `extends` that the theme itself can have. Which of them count on
//! a system, and before which, is the core's answer
//! (`kyubi_core::system_looks::tables_for`, OW-6).

use std::collections::BTreeMap;

use kyubi_core::system_looks::PlatformTable;
use serde_json::Value;

use super::{Part, Reader, Scheme, SchemeKind, quoted};
use crate::read::Severity;
use crate::tree::Node;

/// The table that has those of the systems.
pub(super) const TABLE: &str = "platform";

/// A system that a theme can have values for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Platform {
    /// `windows`.
    Windows,
    /// `macos`.
    MacOs,
    /// `gnome`.
    Gnome,
    /// `kde`.
    Kde,
    /// `linux`: every desktop of Linux and FreeBSD, after its own table.
    Linux,
}

impl Platform {
    /// The five, in the order a file has them.
    pub const ALL: [Self; 5] = [
        Self::Windows,
        Self::MacOs,
        Self::Gnome,
        Self::Kde,
        Self::Linux,
    ];

    /// Its table in `[platform]`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::MacOs => "macos",
            Self::Gnome => "gnome",
            Self::Kde => "kde",
            Self::Linux => "linux",
        }
    }
}

impl From<PlatformTable> for Platform {
    fn from(table: PlatformTable) -> Self {
        match table {
            PlatformTable::Windows => Self::Windows,
            PlatformTable::MacOs => Self::MacOs,
            PlatformTable::Gnome => Self::Gnome,
            PlatformTable::Kde => Self::Kde,
            PlatformTable::Linux => Self::Linux,
        }
    }
}

/// What a theme has of its own for one system.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Overlay {
    /// The id of the theme it extends there.
    pub extends: Option<String>,
    /// Its schemes there.
    pub schemes: BTreeMap<SchemeKind, Scheme>,
    /// The settings it gives there, by their keys.
    pub settings: BTreeMap<&'static str, Value>,
}

impl Reader<'_> {
    /// The table `[platform]`.
    pub(super) fn platforms(&mut self, node: &Node) -> BTreeMap<Platform, Overlay> {
        let mut platforms = BTreeMap::new();
        for entry in self.table(node, TABLE) {
            let Some(platform) = Platform::ALL.into_iter().find(|p| p.name() == entry.key) else {
                let message = format!("Kyubi knows no system called {}", quoted(&entry.key));
                self.report(
                    entry.key_span.clone(),
                    Severity::Warning,
                    "unknown",
                    &message,
                );
                continue;
            };
            platforms.insert(platform, self.overlay(&entry.value, platform));
        }
        platforms
    }

    fn overlay(&mut self, node: &Node, platform: Platform) -> Overlay {
        let mut overlay = Overlay::default();
        let place = format!("{TABLE}.{}", platform.name());
        for entry in self.table(node, &place) {
            let value = &entry.value;
            let scheme = SchemeKind::ALL.into_iter().find(|s| s.name() == entry.key);
            let part = Part::ALL.into_iter().find(|p| p.name() == entry.key);
            if let Some(kind) = scheme {
                let read = self.scheme(value, kind.name());
                overlay.schemes.insert(kind, read);
            } else if let Some(part) = part {
                self.part(value, part, &mut overlay.settings);
            } else if entry.key == "extends" {
                overlay.extends = self.extends(value);
            } else {
                self.unknown(entry, &place);
            }
        }
        overlay
    }
}
