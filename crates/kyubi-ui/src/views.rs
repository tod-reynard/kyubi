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
}

impl ViewKind {
    /// Every kind, in key order.
    pub const ALL: [ViewKind; 5] = [
        ViewKind::Start,
        ViewKind::Navigator,
        ViewKind::AccountManager,
        ViewKind::Settings,
        ViewKind::Log,
    ];

    /// The interned context key: the kind's position plus one.
    pub fn key(self) -> ContextKey {
        let raw = match self {
            ViewKind::Start => 1,
            ViewKind::Navigator => 2,
            ViewKind::AccountManager => 3,
            ViewKind::Settings => 4,
            ViewKind::Log => 5,
        };
        ContextKey::new(raw)
    }

    /// The kind a key was interned from.
    pub fn from_key(key: ContextKey) -> Option<ViewKind> {
        ViewKind::ALL
            .into_iter()
            .find(|kind| kind.key().raw() == key.raw())
    }

    /// The facts the core keeps for a panel of this kind.
    pub fn facts(self) -> PanelFacts {
        let (role, accounts) = match self {
            ViewKind::Start => (PanelRole::Start, PanelAccounts::NoAccount),
            ViewKind::Navigator => (PanelRole::Navigation, PanelAccounts::All),
            ViewKind::AccountManager => (PanelRole::Other, PanelAccounts::All),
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
        }
    }

    /// The view's key context, from the Views table.
    pub fn key_context(self) -> &'static str {
        match self {
            ViewKind::Start => "StartPanel",
            ViewKind::Navigator => "Navigation Navigator",
            ViewKind::AccountManager => "AccountManager",
            ViewKind::Settings => "SettingsEditor",
            ViewKind::Log => "Log",
        }
    }

    /// The panel's empty state: what it shows until accounts exist.
    pub fn empty_state(self) -> &'static [&'static str] {
        match self {
            ViewKind::Start => &[
                "No room open",
                ":  command palette",
                "space o r  navigator      space o a  accounts",
                "ctrl-w v / s  split       ctrl-w h j k l  move focus",
                "space m h  move to the left dock      ctrl-w m  merge tabs",
            ],
            ViewKind::Navigator | ViewKind::AccountManager => {
                &["No accounts", "space o a  add an account"]
            }
            ViewKind::Settings => &["No settings store in this window"],
            ViewKind::Log => &["No log records"],
        }
    }
}
