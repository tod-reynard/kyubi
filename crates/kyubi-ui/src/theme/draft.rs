// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the theme editor changed and has not saved (D889): values that are
//! drawn over the user's own and every theme's, until they are saved in a
//! theme's file or undone.

use std::collections::BTreeMap;

use kyubi_settings::theme::{Change, Colour, Scheme, SchemeKind, Token};
use serde_json::Value;

/// The changes, each value by itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    /// The colours changed.
    schemes: BTreeMap<SchemeKind, Scheme>,
    /// The settings changed that a theme can give (D886), by their keys.
    settings: BTreeMap<&'static str, Value>,
}

impl Draft {
    /// The changed colours of a scheme.
    pub(super) fn scheme(&self, kind: SchemeKind) -> Option<&Scheme> {
        self.schemes.get(&kind)
    }

    /// The colour a token was changed to.
    pub fn colour(&self, kind: SchemeKind, token: Token) -> Option<Colour> {
        self.scheme(kind)?.colours.get(&token).copied()
    }

    /// Changes a token's colour, or takes the change back.
    pub fn set_colour(&mut self, kind: SchemeKind, token: Token, colour: Option<Colour>) {
        let scheme = self.schemes.entry(kind).or_default();
        match colour {
            Some(colour) => scheme.colours.insert(token, colour),
            None => scheme.colours.remove(&token),
        };
        if scheme.colours.is_empty() {
            self.schemes.remove(&kind);
        }
    }

    /// What a setting was changed to.
    pub fn setting(&self, key: &str) -> Option<&Value> {
        self.settings.get(key)
    }

    /// Changes a setting, or takes the change back.
    pub fn set(&mut self, key: &'static str, value: Option<Value>) {
        match value {
            Some(value) => self.settings.insert(key, value),
            None => self.settings.remove(key),
        };
    }

    /// How many values are changed.
    pub fn len(&self) -> usize {
        let colours = self.schemes.values().map(|s| s.colours.len());
        colours.sum::<usize>() + self.settings.len()
    }

    /// Whether nothing is changed.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether a setting is changed.
    pub(super) fn has_settings(&self) -> bool {
        !self.settings.is_empty()
    }

    /// The changes, as a theme's file takes them.
    pub fn changes(&self) -> Vec<Change> {
        let colours = self.schemes.iter().flat_map(|(kind, scheme)| {
            let one =
                |(token, colour): (&Token, &Colour)| Change::Colour(*kind, *token, Some(*colour));
            scheme.colours.iter().map(one)
        });
        let settings = self.settings.iter();
        colours
            .chain(settings.map(|(key, value)| Change::Setting(key, Some(value.clone()))))
            .collect()
    }

    /// Takes back what `change` changed.
    pub fn forget(&mut self, change: &Change) {
        match change {
            Change::Colour(kind, token, _) => self.set_colour(*kind, *token, None),
            Change::Setting(key, _) => self.set(key, None),
        }
    }
}
