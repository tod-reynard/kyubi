// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The views M1 can show. None of them holds an account yet, so each is a
//! single context: the view kind is the whole context, and its interned
//! [`ContextKey`] is the kind's number. The core sees only that key and the
//! facts below ([ui-and-keyboard.md](../../docs/ui-and-keyboard.md#data-model)).

use kyubi_core::layout::{ContextKey, PanelAccounts, PanelFacts, PanelRole};

/// A kind of panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewKind {
    /// The start panel: recent contexts and the main keys.
    Start,
    /// The navigator (D38): an account rail, space tabs and a room tree,
    /// a navigation panel over the window's accounts.
    Navigator,
    /// The account manager.
    AccountManager,
    /// Settings.
    Settings,
    /// The log viewer.
    Log,
    /// The Features view: each account's feature modules and why each is
    /// active or not (features-and-mscs.md, The gate).
    Features,
}

impl ViewKind {
    /// Every kind, in key order.
    pub const ALL: [ViewKind; 6] = [
        ViewKind::Start,
        ViewKind::Navigator,
        ViewKind::AccountManager,
        ViewKind::Settings,
        ViewKind::Log,
        ViewKind::Features,
    ];

    /// The interned context key: the kind's position plus one.
    pub fn key(self) -> ContextKey {
        let raw = match self {
            ViewKind::Start => 1,
            ViewKind::Navigator => 2,
            ViewKind::AccountManager => 3,
            ViewKind::Settings => 4,
            ViewKind::Log => 5,
            ViewKind::Features => 6,
        };
        ContextKey::new(raw)
    }

    /// The kind a key was interned from.
    pub fn from_key(key: ContextKey) -> Option<ViewKind> {
        ViewKind::ALL
            .into_iter()
            .find(|kind| kind.key().raw() == key.raw())
    }

    /// The kind of a name, as [`Self::name`] gives it: what a saved layout
    /// names a view by.
    pub fn from_name(name: &str) -> Option<ViewKind> {
        ViewKind::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// The facts the core keeps for a panel of this kind.
    pub fn facts(self) -> PanelFacts {
        let (role, accounts) = match self {
            ViewKind::Start => (PanelRole::Start, PanelAccounts::NoAccount),
            ViewKind::Navigator => (PanelRole::Navigation, PanelAccounts::All),
            ViewKind::AccountManager | ViewKind::Features => (PanelRole::Other, PanelAccounts::All),
            ViewKind::Settings | ViewKind::Log => (PanelRole::Other, PanelAccounts::NoAccount),
        };
        PanelFacts {
            context: self.key(),
            role,
            accounts,
            per_room: false,
        }
    }

    /// The view's name in snapshots and accessibility IDs.
    pub fn name(self) -> &'static str {
        match self {
            ViewKind::Start => "start",
            ViewKind::Navigator => "navigator",
            ViewKind::AccountManager => "account_manager",
            ViewKind::Settings => "settings",
            ViewKind::Log => "log",
            ViewKind::Features => "features",
        }
    }

    /// The tab title and accessible label.
    pub fn title(self) -> &'static str {
        match self {
            ViewKind::Start => "Start",
            ViewKind::Navigator => "Navigator",
            ViewKind::AccountManager => "Accounts",
            ViewKind::Settings => "Settings",
            ViewKind::Log => "Log",
            ViewKind::Features => "Features",
        }
    }

    /// The view's key context, from the Views table.
    pub fn key_context(self) -> &'static str {
        match self {
            ViewKind::Start => "StartPanel",
            ViewKind::Navigator => "Navigation Navigator",
            ViewKind::AccountManager => "AccountManager",
            ViewKind::Settings => "SettingsEditor",
            ViewKind::Log => "LogViewer",
            ViewKind::Features => "Features",
        }
    }

    /// The panel's empty state: the lines it shows while it has nothing
    /// else to draw.
    pub fn empty_state(self) -> &'static [&'static str] {
        match self {
            // It draws the keys that lead on under this, from the keymap in
            // force (`Workspace::render_start`).
            ViewKind::Start => &["No room open"],
            // Both draw themselves with no account too, each with its way
            // to add one.
            ViewKind::Navigator | ViewKind::AccountManager => &[],
            ViewKind::Features => &["No accounts"],
            ViewKind::Settings => &["No settings store in this window"],
            ViewKind::Log => &["No log records"],
        }
    }
}
