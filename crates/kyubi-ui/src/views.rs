// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The views M1 can show. None of them holds an account yet, so each is a
//! single context: the view kind is the whole context, and its interned
//! [`ContextKey`] is the kind's number. The core sees only that key and the
//! facts below ([ui-and-keyboard.md](../../docs/ui-and-keyboard.md#data-model)).
//! A new-tab panel is the exception: each is made with a key of its own.

use kyubi_core::layout::{ContextKey, PanelAccounts, PanelFacts, PanelRole, Region, ViewHome};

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
    /// The Labs view: each account's feature modules and why each is
    /// active or not (features-and-mscs.md, The gate).
    Features,
    /// A new-tab panel (D104, D112): a filtered list of what opens in a
    /// tab, opening what is chosen in its place. Each one is made with a
    /// context key of its own (`Workspace::new_tab_facts`), so that an
    /// open never finds one by its key; this kind's key names none of them.
    NewTab,
    /// The inbox (D430): the unread rooms of every account of the window,
    /// each with the messages that notified, and the invitations.
    Notifications,
    /// The privacy dashboard (D590): what the accounts of the window's
    /// profile give away, and the way to each remedy.
    PrivacyDashboard,
    /// The background tasks of the window's profile (D680).
    Tasks,
    /// The theme editor (D889): the colours, shape, fonts and icons of the
    /// theme in use, changed beside the live interface.
    ThemeEditor,
    /// The 2D profile network map (D1070): locally synced spaces, rooms,
    /// active people, directed space relationships and live message signals.
    NetworkMap,
}

impl ViewKind {
    /// Every kind, in key order.
    pub const ALL: [ViewKind; 12] = [
        ViewKind::Start,
        ViewKind::Navigator,
        ViewKind::AccountManager,
        ViewKind::Settings,
        ViewKind::Log,
        ViewKind::Features,
        ViewKind::NewTab,
        ViewKind::Notifications,
        ViewKind::PrivacyDashboard,
        ViewKind::Tasks,
        ViewKind::ThemeEditor,
        ViewKind::NetworkMap,
    ];

    /// The views a new-tab panel offers after the rooms, in the order it
    /// lists them (D112).
    pub const OFFERED: [ViewKind; 10] = [
        ViewKind::Navigator,
        ViewKind::Notifications,
        ViewKind::NetworkMap,
        ViewKind::Settings,
        ViewKind::AccountManager,
        ViewKind::PrivacyDashboard,
        ViewKind::Tasks,
        ViewKind::ThemeEditor,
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
            ViewKind::NewTab => 7,
            ViewKind::Notifications => 8,
            ViewKind::PrivacyDashboard => 9,
            ViewKind::Tasks => 10,
            ViewKind::ThemeEditor => 11,
            ViewKind::NetworkMap => 12,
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
            ViewKind::Navigator | ViewKind::Notifications => {
                (PanelRole::Navigation, PanelAccounts::All)
            }
            ViewKind::AccountManager
            | ViewKind::Features
            | ViewKind::PrivacyDashboard
            | ViewKind::Tasks
            | ViewKind::NetworkMap => (PanelRole::Other, PanelAccounts::All),
            ViewKind::Settings | ViewKind::Log | ViewKind::NewTab | ViewKind::ThemeEditor => {
                (PanelRole::Other, PanelAccounts::NoAccount)
            }
        };
        PanelFacts {
            context: self.key(),
            role,
            accounts,
            per_room: false,
        }
    }

    /// The dock the view belongs in: where it opens, and where it goes back
    /// to when it is closed elsewhere (D780). A new view that opens in a dock
    /// is named here too.
    pub fn home(self) -> Option<Region> {
        match self {
            ViewKind::Log | ViewKind::Notifications | ViewKind::Tasks => Some(Region::Bottom),
            // Beside what it changes.
            ViewKind::ThemeEditor => Some(Region::Right),
            _ => None,
        }
    }

    /// The view that the button of an empty dock opens there (D1211): the
    /// inbox below, and the theme editor at the right.
    pub fn first_in(dock: Region) -> Option<Self> {
        [Self::Notifications, Self::ThemeEditor]
            .into_iter()
            .find(|view| view.home() == Some(dock))
    }

    /// The views that belong in a dock, as the core takes them.
    pub fn homes() -> Vec<ViewHome> {
        ViewKind::ALL
            .into_iter()
            .filter_map(|kind| {
                Some(ViewHome {
                    view: kind.key(),
                    dock: kind.home()?,
                })
            })
            .collect()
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
            ViewKind::NewTab => "new_tab",
            ViewKind::Notifications => "notifications",
            ViewKind::PrivacyDashboard => "privacy_dashboard",
            ViewKind::Tasks => "tasks",
            ViewKind::ThemeEditor => "theme_editor",
            ViewKind::NetworkMap => "network_map",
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
            ViewKind::Features => "Labs",
            ViewKind::NewTab => "New tab",
            ViewKind::Notifications => "Inbox",
            ViewKind::PrivacyDashboard => "Privacy",
            ViewKind::Tasks => "Tasks",
            ViewKind::ThemeEditor => "Theme",
            ViewKind::NetworkMap => "Network map",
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
            ViewKind::NewTab => "NewTab",
            ViewKind::Notifications => "Navigation Notifications",
            ViewKind::PrivacyDashboard => "PrivacyDashboard",
            ViewKind::Tasks => "BackgroundTasks",
            ViewKind::ThemeEditor => "ThemeEditor",
            ViewKind::NetworkMap => "NetworkMap",
        }
    }

    /// The panel's empty state: the lines it shows while it has nothing
    /// else to draw.
    pub fn empty_state(self) -> &'static [&'static str] {
        match self {
            // It draws the next steps as buttons under this
            // (`Workspace::render_start`).
            ViewKind::Start => &["No room open"],
            // The navigator and the account manager draw themselves with no
            // account too, each with its way to add one; a new-tab panel
            // draws its list, which says when nothing matches, and so do the
            // inbox, the privacy dashboard, the background tasks and the
            // network map.
            ViewKind::Navigator
            | ViewKind::AccountManager
            | ViewKind::NewTab
            | ViewKind::Notifications
            | ViewKind::PrivacyDashboard
            | ViewKind::Tasks
            | ViewKind::ThemeEditor
            | ViewKind::NetworkMap => &[],
            ViewKind::Features => &["No accounts"],
            ViewKind::Settings => &["No settings store in this window"],
            ViewKind::Log => &["No log records"],
        }
    }
}
