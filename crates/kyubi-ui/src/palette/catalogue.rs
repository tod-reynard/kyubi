// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the command palette says of each of kyubi's own actions (D165;
//! [ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#command-palette)):
//! a title in plain words, a group, and where the action does something. An
//! action is offered only there, and one with no row here is never offered:
//! `workspace::palette_tests` names each of those, and checks that every
//! keymap preset binds it where it acts or that an offered action does the
//! same.
//!
//! The table's order is the order the palette lists its entries in while
//! nothing is typed, and the order of entries the query fits equally well:
//! what a newcomer looks for first, then what the focused panel can do, then
//! the layout. The feature modules' entries are their own
//! (`kyubi_feature_api::actions::PaletteEntry`) and stand before the
//! layout's.

use gpui::Action;
use kyubi_matrix::markdown::NO_NAME;
use kyubi_settings::groups::{RoomRows, RoomSort};

use super::Offer;
use crate::accounts::{self, CopyPlain, Text, navigator};
use crate::actions::{self, RegionArg, Side, Towards, appearance};
use crate::notify::actions::DoNotDisturb;
use crate::workspace::layouts::Preset;
use crate::workspace::quiet_actions::{
    LevelArg, Levels, Mute, SetLevel, SetRoomMentions, Unmute, Why,
};
use crate::workspace::status_bar::actions as status_bar;

/// An entry made from what the workspace offers.
pub(crate) struct Filled {
    /// The action, with its arguments.
    pub(super) action: Box<dyn Action>,
    /// What it reads as.
    pub(super) title: Text,
    /// Whether an argument is a place among the accounts, spaces, tabs,
    /// groups or reactions of the moment. Such an entry is not listed first
    /// once it was run: when the places change it names something else (D334).
    pub(super) by_place: bool,
}

impl Filled {
    /// The same, with a place for an argument.
    fn by_place(self) -> Self {
        Self {
            by_place: true,
            ..self
        }
    }
}

/// What the palette does with one action.
#[derive(Clone, Copy)]
pub(crate) enum Entry {
    /// One entry, with this title. The words after it find the entry and
    /// are not shown.
    One(&'static str, &'static str),
    /// As [`Entry::One`], while a message is selected.
    OnMessage((&'static str, &'static str)),
    /// An entry for each set of arguments worth offering now.
    Each(fn(&Offer) -> Vec<Filled>),
}

/// One action's row.
#[derive(Clone, Copy)]
pub(crate) struct Row {
    /// The action's name.
    pub(crate) name: &'static str,
    /// The group shown beside the title.
    pub(crate) group: &'static str,
    /// The key-context predicate of the panels the action does something
    /// in; empty for one that works from anywhere.
    pub(crate) when: &'static str,
    /// The entry or entries.
    pub(crate) entry: Entry,
}

const APP: &str = "App";
const GO: &str = "Go to";
const ROOM: &str = "Room";
pub(crate) const MESSAGE: &str = "Message";
const MEMBERS: &str = "Members";
const ACCOUNTS: &str = "Accounts";
const NAVIGATOR: &str = "Navigator";
const VERIFICATION: &str = "Verification";
const SETTINGS: &str = "Settings";
const LOG: &str = "Log";
const INBOX: &str = "Inbox";
const TASKS: &str = "Tasks";
const PRIVACY: &str = "Privacy";
const THEME: &str = "Theme";
const NETWORK_MAP: &str = "Network map";
const SEARCH: &str = "Search";
/// The group whose first row the modules' entries stand before.
pub(super) const LAYOUT: &str = "Layout";

const ANYWHERE: &str = "";
const IN_TIMELINE: &str = "Timeline";
/// A room's timeline, also while one writes in it.
const IN_ROOM: &str = "Timeline || (Timeline > Composer > Input)";
/// The panels whose messages one acts on: a room's and a thread's (D1436).
const IN_TALK: &str = "Timeline || ThreadPanel";
/// Every panel that shows messages.
const IN_MESSAGES: &str = "Timeline || ThreadPanel || EventPanel";
const IN_MEMBERS: &str = "Members";
const IN_MANAGE: &str = "Manage";
const IN_SEVERAL: &str = "SeveralRooms";
/// Where a room the account is not in is shown or selected.
const NOT_JOINED: &str = "Invitation || Navigator || Invites";
/// Where a room the account may not be in is named.
const BEFORE_JOINING: &str = "Timeline || ThreadPanel || EventPanel || Invitation || Navigator || SpaceBrowser || NavigatorDialog || (CreateJoinField > Input)";
const IN_EVENT: &str = "EventPanel";
/// Where a room the account was put out of is shown or selected (D438).
const WAS_PUT_OUT: &str = "Timeline || ThreadPanel || Notifications";
const IN_NAVIGATOR: &str = "Navigator";
const IN_ACCOUNTS: &str = "AccountManager";
const IN_DEVICES: &str = "AccountManager && devices";
const IN_EXITS: &str = "VpnExits";
const IN_LOG: &str = "LogViewer";
const IN_INBOX: &str = "Notifications";
/// The inbox's tab of those who ask to join (D742).
const IN_REQUESTS: &str = "Requests";
const IN_TASKS: &str = "BackgroundTasks";
/// Where a command that goes on has its question or its row.
const AT_TASK: &str = "BackgroundTasks || Acting || RoomsQuestion || DeletingMessages || manage_saving || SeveralRooms";
const IN_PRIVACY: &str = "PrivacyDashboard";
const IN_THEME: &str = "ThemeEditor";
const IN_NETWORK_MAP: &str = "NetworkMap";
const IN_SEARCH: &str = "MessageSearch";
const IN_ROOM_INFO: &str = "RoomInfo";
const IN_PERSON: &str = "Person";
const IN_SETTINGS: &str = "SettingsEditor";
/// While the settings shown are open in a text editor.
const IN_TEXT: &str = "SettingsEditor && text_open";
const IN_VERIFICATION: &str = "Verification";

const fn one(
    group: &'static str,
    when: &'static str,
    name: &'static str,
    title: &'static str,
) -> Row {
    found_by(group, when, name, title, "")
}

/// As [`one`], found by `words` too.
const fn found_by(
    group: &'static str,
    when: &'static str,
    name: &'static str,
    title: &'static str,
    words: &'static str,
) -> Row {
    Row {
        name,
        group,
        when,
        entry: Entry::One(title, words),
    }
}

/// An action on the selected message of a room's own timeline, which a
/// thread has nothing for.
const fn on_room_message(name: &'static str, title: &'static str) -> Row {
    Row {
        name,
        group: MESSAGE,
        when: IN_TIMELINE,
        entry: Entry::OnMessage((title, "")),
    }
}

/// An action on the selected message of a room or a thread (D1436).
const fn on_message(name: &'static str, title: &'static str) -> Row {
    Row {
        name,
        group: MESSAGE,
        when: IN_TALK,
        entry: Entry::OnMessage((title, "")),
    }
}

const fn each(
    group: &'static str,
    when: &'static str,
    name: &'static str,
    fill: fn(&Offer) -> Vec<Filled>,
) -> Row {
    Row {
        name,
        group,
        when,
        entry: Entry::Each(fill),
    }
}

/// What Vim's command line calls some of the actions (D563), for those who
/// type it after `:`.
pub(crate) const VIM_NAMES: &[(&str, &[&str])] = &[
    (
        "tab_group::Close",
        &["q", "quit", "clo", "close", "tabc", "tabclose"],
    ),
    ("app::Quit", &["qa", "qall", "quita", "quitall"]),
    ("tab_group::SplitRight", &["vs", "vsp", "vsplit", "vnew"]),
    ("tab_group::SplitDown", &["sp", "split", "new"]),
    ("tab_group::CloseOthers", &["on", "only"]),
    ("tab_group::CloseOtherTabs", &["tabo", "tabonly"]),
    ("tab_group::ListTabs", &["tabs"]),
    ("workspace::NewTab", &["tabnew", "tabe", "tabedit"]),
    (
        "switcher::Open",
        &["e", "edit", "b", "buffer", "ls", "buffers"],
    ),
    ("workspace::OpenSettings", &["se", "set"]),
];

/// The actions the palette offers, once each.
pub(crate) const ROWS: &[Row] = &[
    // What a newcomer looks for.
    found_by(
        GO,
        ANYWHERE,
        "switcher::Open",
        "Go to a room, a space or a view",
        "find open switch quick switcher jump chat person",
    ),
    found_by(
        APP,
        ANYWHERE,
        "workspace::OpenSettings",
        "Open settings",
        "preferences options configuration",
    ),
    one(GO, ANYWHERE, "workspace::NewTab", "Open a new tab"),
    found_by(
        GO,
        ANYWHERE,
        "navigator::OpenCreateJoin",
        "Create or join a room or space",
        "new address alias start chat",
    ),
    found_by(
        GO,
        ANYWHERE,
        "profile::OpenSwitcher",
        "Switch profile",
        "profiles identity connect",
    ),
    found_by(
        GO,
        ANYWHERE,
        "link_question::GoTo",
        "Go to the question about a link from outside",
        "browser matrix kyubi address open",
    ),
    one(
        GO,
        ANYWHERE,
        "link_question::Dismiss",
        "Don\u{2019}t open the link from outside",
    ),
    each(GO, ANYWHERE, "profile::Switch", switch_profiles),
    one(
        GO,
        ANYWHERE,
        "profile::ConnectNow",
        "Connect the waiting profile now",
    ),
    one(
        GO,
        ANYWHERE,
        "profile::Next",
        "Go to the next connected profile",
    ),
    one(
        GO,
        ANYWHERE,
        "profile::Previous",
        "Go to the previous connected profile",
    ),
    found_by(
        APP,
        ANYWHERE,
        "workspace::OpenAccountManager",
        "Open accounts",
        "manage remove rename devices sign out log out",
    ),
    found_by(
        APP,
        ANYWHERE,
        "account_manager::Add",
        "Add an account",
        "log in login sign in",
    ),
    found_by(
        APP,
        ANYWHERE,
        "profile::Create",
        "Create a profile",
        "new add identity separate accounts",
    ),
    one(APP, ANYWHERE, "profile::Rename", "Rename this profile"),
    found_by(
        APP,
        ANYWHERE,
        "profile::Delete",
        "Delete this profile",
        "remove erase",
    ),
    found_by(
        APP,
        ANYWHERE,
        "profile::MoveAccount",
        "Move the account to another profile",
        "separate identity transfer",
    ),
    found_by(
        APP,
        ANYWHERE,
        "profile::Unload",
        "Disconnect this profile",
        "unload stop offline lock close",
    ),
    found_by(
        APP,
        ANYWHERE,
        "tor::Restart",
        "Restart Tor",
        "network connection stuck blocked",
    ),
    each(APP, ANYWHERE, "workspace::ToggleDock", toggle_docks),
    each(APP, ANYWHERE, "notifications::DoNotDisturb", do_not_disturb),
    each(ROOM, ANYWHERE, "notifications::Mute", mute),
    each(ROOM, ANYWHERE, "notifications::Unmute", unmute),
    each(ROOM, ANYWHERE, "notifications::Why", why),
    each(ROOM, ANYWHERE, "notifications::Levels", levels),
    each(ROOM, ANYWHERE, "notifications::SetLevel", set_level),
    each(
        ROOM,
        ANYWHERE,
        "notifications::SetRoomMentions",
        room_mentions,
    ),
    each(APP, ANYWHERE, "appearance::SetMode", theme_modes),
    each(APP, ANYWHERE, "appearance::SetContrast", contrasts),
    each(APP, ANYWHERE, "appearance::SelectTheme", themes),
    found_by(
        APP,
        ANYWHERE,
        "appearance::UseKyubiTheme",
        "Use Kyubi's own theme",
        "colours look reset default",
    ),
    found_by(
        APP,
        ANYWHERE,
        "appearance::RemoveOwnColours",
        "Remove your own colours",
        "theme look reset custom",
    ),
    found_by(
        APP,
        ANYWHERE,
        "appearance::OpenThemesFolder",
        "Open the folder of your themes",
        "colours look file add install",
    ),
    found_by(
        APP,
        ANYWHERE,
        "appearance::ReloadThemes",
        "Read your themes again",
        "reload refresh colours look file",
    ),
    found_by(
        APP,
        ANYWHERE,
        "appearance::UseThemeFonts",
        "Use the fonts that the theme brings",
        "typeface allow yes trust",
    ),
    found_by(
        APP,
        ANYWHERE,
        "appearance::KeepOwnFonts",
        "Keep Kyubi's own fonts in place of the theme's",
        "typeface refuse no deny",
    ),
    found_by(
        APP,
        ANYWHERE,
        "app::ZoomIn",
        "Zoom in",
        "larger bigger text font size scale",
    ),
    found_by(
        APP,
        ANYWHERE,
        "app::ZoomOut",
        "Zoom out",
        "smaller text font size scale",
    ),
    one(APP, ANYWHERE, "app::ResetZoom", "Reset the zoom to 100 %"),
    found_by(
        APP,
        ANYWHERE,
        "app::ToggleFullScreen",
        "Turn full screen on or off",
        "fullscreen full screen maximize",
    ),
    found_by(
        APP,
        ANYWHERE,
        "status_bar::Dismiss",
        "Dismiss the message in the status bar",
        "clear close",
    ),
    one(
        GO,
        ANYWHERE,
        "notifications::Open",
        "Go to the latest notification",
    ),
    found_by(
        GO,
        ANYWHERE,
        "notifications::OpenInbox",
        "Open the inbox",
        "notifications notification center unread mentions missed catch up",
    ),
    found_by(
        GO,
        ANYWHERE,
        "notifications::ToggleInbox",
        "Show or hide the inbox",
        "notifications notification center toggle",
    ),
    found_by(
        GO,
        ANYWHERE,
        "notifications::OpenNextUnread",
        "Go to the next unread room",
        "mention notification catch up",
    ),
    one(
        INBOX,
        IN_INBOX,
        "notifications::WriteSelected",
        "Open the selected message or room and write there",
    ),
    one(
        INBOX,
        IN_INBOX,
        "notifications::PreviewSelected",
        "Show the selected message or room and stay in the inbox",
    ),
    each(
        INBOX,
        IN_INBOX,
        "notifications::SplitSelected",
        split_from_inbox,
    ),
    one(
        INBOX,
        IN_INBOX,
        "notifications::MarkRead",
        "Mark the selected room read",
    ),
    one(
        INBOX,
        IN_INBOX,
        "notifications::MarkReadAlone",
        "Mark the selected room read for its account only",
    ),
    one(
        INBOX,
        IN_INBOX,
        "notifications::OpenAs",
        "Open the selected message in another account",
    ),
    one(
        INBOX,
        IN_INBOX,
        "notifications::MarkAllRead",
        "Mark every room the inbox shows read",
    ),
    one(
        INBOX,
        IN_INBOX,
        "notifications::ToggleRead",
        "Show or hide the messages already read",
    ),
    one(
        INBOX,
        IN_INBOX,
        "notifications::ToggleBans",
        "Show or hide bans from rooms you were never in",
    ),
    one(
        INBOX,
        IN_INBOX,
        "notifications::ShowMore",
        "Show all messages of the selected room, or fewer",
    ),
    one(
        INBOX,
        IN_INBOX,
        "notifications::LookFurther",
        "Look for older unread messages of the selected room",
    ),
    one(
        INBOX,
        IN_INBOX,
        "notifications::CheckRooms",
        "Look further back in the rooms not checked yet",
    ),
    one(
        INBOX,
        IN_REQUESTS,
        "notifications::LetIn",
        "Let the person who asks to join in",
    ),
    one(
        INBOX,
        IN_REQUESTS,
        "notifications::TurnDown",
        "Turn the selected request to join down",
    ),
    one(
        INBOX,
        IN_REQUESTS,
        "notifications::BanAsker",
        "Ban the person who asks to join",
    ),
    each(GO, ANYWHERE, "notifications::SetTab", inbox_tabs),
    each(INBOX, IN_INBOX, "notifications::SetFilter", inbox_filters),
    found_by(
        GO,
        ANYWHERE,
        "tasks::Open",
        "Open the tasks",
        "background queue progress running jobs bulk downloads activity",
    ),
    found_by(
        TASKS,
        ANYWHERE,
        "tasks::Toggle",
        "Show or hide the tasks",
        "background jobs progress queue toggle",
    ),
    found_by(
        TASKS,
        AT_TASK,
        "tasks::TogglePause",
        "Pause this task or go on with it",
        "resume continue hold",
    ),
    found_by(
        TASKS,
        IN_TASKS,
        "tasks::Cancel",
        "Cancel the selected task",
        "stop abort end",
    ),
    found_by(
        TASKS,
        IN_TASKS,
        "tasks::TryAgain",
        "Try the rest of the selected task again",
        "retry continue",
    ),
    one(
        TASKS,
        IN_TASKS,
        "tasks::Clear",
        "Take the selected task off the list",
    ),
    one(
        TASKS,
        IN_TASKS,
        "tasks::OpenSelected",
        "Open the selected task or its room",
    ),
    one(
        TASKS,
        IN_TASKS,
        "tasks::Unfold",
        "Show the steps of the selected task",
    ),
    one(
        TASKS,
        IN_TASKS,
        "tasks::Fold",
        "Hide the steps of the selected task",
    ),
    found_by(
        TASKS,
        ANYWHERE,
        "tasks::TogglePauseAll",
        "Pause all tasks or go on with them",
        "background resume continue hold",
    ),
    one(
        TASKS,
        ANYWHERE,
        "tasks::ClearFinished",
        "Clear the finished tasks",
    ),
    found_by(
        TASKS,
        AT_TASK,
        "tasks::ToBackground",
        "Continue this command in the background",
        "hide close question",
    ),
    found_by(
        GO,
        ANYWHERE,
        "privacy::OpenDashboard",
        "Open the privacy dashboard",
        "security audit exposure findings sessions address",
    ),
    found_by(
        GO,
        ANYWHERE,
        "theme_editor::Open",
        "Edit the theme",
        "editor colours colors fonts icons corners shape appearance",
    ),
    found_by(
        GO,
        ANYWHERE,
        "network_map::Open",
        "Open the profile network map",
        "graph spaces rooms people activity topology map",
    ),
    found_by(
        GO,
        ANYWHERE,
        "network_map::Toggle",
        "Open or close the profile network map",
        "graph spaces rooms topology map toggle",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::OpenSelected",
        "Open the selected room from the network map",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::TogglePin",
        "Pin or unpin the selected node",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::ToggleHierarchy",
        "Show or hide space hierarchy arcs",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::ToggleHulls",
        "Show or hide the outlines of spaces",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::TogglePeople",
        "Show or hide observed people",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::ToggleCircles",
        "Draw the network map's nodes as circles, or in a shape for each type",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::ToggleTypeColours",
        "Colour the network map's nodes by type, or each by itself",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::TogglePictures",
        "Show or hide pictures in the network map",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::ToggleSpaceRooms",
        "Count rooms in the size of the network map's spaces, or not",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::ToggleTalk",
        "Draw replies and mentions in the network map as lines between people, or not",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::FilterNode",
        "Show only the selected node and its connections, or stop that",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::HideNode",
        "Hide the selected node in the network map",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::ShowHidden",
        "Show the network map's hidden nodes again",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::ClearFilter",
        "Show everything in the network map again",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::ToggleSignals",
        "Pause or resume live message signals",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::BurstSignals",
        "Emit sample message signals",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::ZoomIn",
        "Zoom the network map in",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::ZoomOut",
        "Zoom the network map out",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::FindNode",
        "Find a room, a space or a person in the network map",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::Fit",
        "Fit the network map to view",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::Reseed",
        "Re-settle the network map layout",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::ResetLayout",
        "Reset network map layout and clear pins",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::ResetForces",
        "Reset network map physics forces to defaults",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::ResetLimits",
        "Reset the network map's people limits to the settings",
    ),
    each(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::EditNumber",
        network_map_numbers,
    ),
    each(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::Pan",
        network_map_pans,
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::ToggleControls",
        "Show or hide network map display and force controls",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::ToggleInspector",
        "Show or hide the network map inspector",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::ToggleLegend",
        "Show or hide the network map legend",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::SyncMembers",
        "Fetch missing room member lists",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::FetchSelectedMembers",
        "Fetch the member list of the selected room",
    ),
    one(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::CancelSyncMembers",
        "Cancel fetching room member lists",
    ),
    each(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::SetAccountFilter",
        network_map_accounts,
    ),
    each(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::SetSizeMode",
        network_map_size_modes,
    ),
    each(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::SetDirects",
        network_map_directs,
    ),
    each(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::SetWindow",
        network_map_windows,
    ),
    each(
        NETWORK_MAP,
        IN_NETWORK_MAP,
        "network_map::SetLabels",
        network_map_labels,
    ),
    each(THEME, IN_THEME, "theme_editor::ShowTab", theme_tabs),
    one(
        THEME,
        IN_THEME,
        "theme_editor::Edit",
        "Type or choose the selected value",
    ),
    one(
        THEME,
        IN_THEME,
        "theme_editor::ChooseTheme",
        "Choose another theme from the list",
    ),
    one(
        THEME,
        IN_THEME,
        "theme_editor::Fix",
        "Make the selected colour readable",
    ),
    one(
        THEME,
        IN_THEME,
        "theme_editor::PointAt",
        "Point at a colour in the window",
    ),
    one(
        THEME,
        IN_THEME,
        "theme_editor::Reset",
        "Take back the change of the selected value",
    ),
    one(
        THEME,
        IN_THEME,
        "theme_editor::UndoAll",
        "Take back every change that is not saved",
    ),
    one(
        THEME,
        IN_THEME,
        "theme_editor::Save",
        "Save the changes in your own theme",
    ),
    one(
        THEME,
        IN_THEME,
        "theme_editor::SaveAsNew",
        "Save the changes as a new theme",
    ),
    one(
        THEME,
        IN_THEME,
        "theme_editor::PutAside",
        "Put your own copy of the theme aside",
    ),
    each(PRIVACY, IN_PRIVACY, "privacy::Fix", fix_findings),
    one(
        PRIVACY,
        IN_PRIVACY,
        "privacy::Dismiss",
        "Dismiss the selected finding, or bring it back",
    ),
    one(
        PRIVACY,
        IN_PRIVACY,
        "privacy::Check",
        "Ask the selected account's homeserver what it has",
    ),
    one(
        PRIVACY,
        IN_PRIVACY,
        "privacy::CheckAll",
        "Ask the homeserver of every account, one after another",
    ),
    one(
        PRIVACY,
        IN_PRIVACY,
        "privacy::ToggleAddress",
        "Show or hide the selected account's IP address",
    ),
    one(
        PRIVACY,
        IN_PRIVACY,
        "privacy::ToggleAddresses",
        "Show or hide the addresses of every account",
    ),
    one(
        PRIVACY,
        IN_PRIVACY,
        "privacy::MarkHomeNetwork",
        "Mark the selected account's network as my home network, or take the mark off",
    ),
    one(
        PRIVACY,
        IN_PRIVACY,
        "privacy::ToggleDismissed",
        "Show or hide the dismissed findings",
    ),
    each(PRIVACY, IN_PRIVACY, "privacy::SetFilter", finding_filters),
    each(
        PRIVACY,
        IN_PRIVACY,
        "privacy::ShowAccount",
        finding_accounts,
    ),
    each(GO, ANYWHERE, "navigator::BrowseNthAccount", browse_accounts),
    each(GO, ANYWHERE, "navigator::ShowNthSpace", show_spaces),
    each(GO, ANYWHERE, "navigator::ShowDirect", show_direct),
    each(GO, ANYWHERE, "navigator::ShowOutside", show_outside),
    one(
        GO,
        ANYWHERE,
        "navigator::FindRoom",
        "Find a room in the navigator",
    ),
    one(
        GO,
        ANYWHERE,
        "workspace::OpenNavigator",
        "Go to the navigator",
    ),
    each(APP, ANYWHERE, "verification::Open", verify),
    each(APP, ANYWHERE, "account::OpenSettings", account_settings),
    one(APP, ANYWHERE, "workspace::OpenLog", "Open the log"),
    one(
        APP,
        ANYWHERE,
        "log::OpenReports",
        "Show the reports of freezes and crashes",
    ),
    one(
        APP,
        ANYWHERE,
        "workspace::ToggleLog",
        "Show or hide the log",
    ),
    each(APP, ANYWHERE, "status_bar::Toggle", status_parts),
    found_by(
        APP,
        ANYWHERE,
        "features::Open",
        "See the experiments in Labs",
        "features open experimental which are on server supports",
    ),
    one(
        APP,
        ANYWHERE,
        "hint::Start",
        "Press anything on screen by its label",
    ),
    found_by(
        APP,
        ANYWHERE,
        "context_menu::Open",
        "Open the menu of what is selected",
        "context right click",
    ),
    found_by(
        APP,
        ANYWHERE,
        "app::Lock",
        "Lock Kyubi until the passphrase is entered",
        "password secure away",
    ),
    found_by(
        APP,
        ANYWHERE,
        "passphrase::Set",
        "Protect Kyubi with a passphrase",
        "password lock encryption keys keyring key file",
    ),
    found_by(
        APP,
        ANYWHERE,
        "passphrase::Change",
        "Change the passphrase",
        "password lock key file",
    ),
    found_by(
        APP,
        ANYWHERE,
        "passphrase::UseKeyring",
        "Keep the keys in the system's keyring",
        "password remove passphrase keychain",
    ),
    found_by(APP, ANYWHERE, "app::Quit", "Quit Kyubi", "exit close"),
    // The room a timeline shows, and its selected message.
    one(
        ROOM,
        "(Timeline || ThreadPanel) && !Input",
        "timeline::FocusComposer",
        "Write a message",
    ),
    found_by(
        ROOM,
        "Timeline || ThreadPanel || Composer",
        "composer::Attach",
        "Attach a file",
        "upload send image",
    ),
    found_by(
        ROOM,
        "Timeline || Composer || Input",
        "composer::PastePlain",
        "Paste as plain text",
        "without formatting markdown clipboard",
    ),
    found_by(
        ROOM,
        "Composer",
        "composer::PickEmoji",
        "Insert an emoji",
        "smiley symbol",
    ),
    found_by(
        ROOM,
        "Composer",
        "composer::SuggestSpelling",
        "Suggest a spelling",
        "spellcheck typo misspelled word correct fix",
    ),
    found_by(
        ROOM,
        "Composer",
        "composer::NextMisspelling",
        "Go to the next misspelled word",
        "spellcheck spelling typo",
    ),
    found_by(
        ROOM,
        "Composer",
        "composer::PreviousMisspelling",
        "Go to the previous misspelled word",
        "spellcheck spelling typo",
    ),
    found_by(
        ROOM,
        "Composer",
        "composer::AddToDictionary",
        "Add the misspelled word to your dictionary",
        "spellcheck spelling learn ignore",
    ),
    found_by(
        ROOM,
        "Composer",
        "composer::OpenDictionary",
        "Open your dictionary",
        "spellcheck spelling words learned remove",
    ),
    found_by(
        ROOM,
        "Composer || PollDialog",
        "composer::TogglePoll",
        "Open or close a new poll",
        "create vote survey question",
    ),
    found_by(
        ROOM,
        "Composer",
        "composer::ToggleReplyBell",
        "Notify the person you reply to, or not",
        "bell mention ping mute silent reply",
    ),
    found_by(
        ROOM,
        "Composer",
        "composer::GoToReplied",
        "Go to the message you are replying to",
        "answer original jump show",
    ),
    found_by(
        ROOM,
        "Composer",
        "composer::CancelReply",
        "Cancel the reply",
        "stop answering clear",
    ),
    // The contexts its keys are bound in, one after the other.
    each(
        ROOM,
        "(((Composer || MessageText) && modal == vim) > Input) \
         || (((Composer || MessageText) && vim_mode == normal) > Input) \
         || (((Composer || MessageText) && modal == vim && vim_mode != insert) > Input) \
         || ((Composer && modal == vim && vim_mode != insert) > Input)",
        "vim::Press",
        leave_mode,
    ),
    found_by(
        ROOM,
        "Composer",
        "composer::PickSticker",
        "Send a sticker",
        "stickers custom image pack",
    ),
    found_by(
        ROOM,
        "Timeline || ThreadPanel || Composer",
        "composer::StartCommand",
        "Run a slash command",
        "slash commands me shrug join leave invite kick ban",
    ),
    found_by(
        ROOM,
        ANYWHERE,
        "broadcast::Stop",
        "Stop sending to several rooms",
        "broadcast cancel",
    ),
    found_by(
        ROOM,
        ANYWHERE,
        "broadcast::RetryFailed",
        "Send again to the rooms not reached",
        "broadcast retry failed",
    ),
    found_by(
        ROOM,
        ANYWHERE,
        "broadcast::DismissFailed",
        "Forget the rooms not reached",
        "broadcast dismiss failed",
    ),
    on_message("timeline::Reply", "Reply to the selected message"),
    on_message("timeline::PickReaction", "React to the selected message"),
    found_by(
        MESSAGE,
        "Timeline || ThreadPanel",
        "timeline::MentionSender",
        "Mention the selected message's sender",
        "ping @",
    ),
    each(MESSAGE, IN_TALK, "timeline::QuickReact", quick_reactions),
    each(
        MESSAGE,
        IN_TALK,
        "timeline::ToggleNthReaction",
        toggle_reactions,
    ),
    each(MESSAGE, IN_TALK, "timeline::PressButton", press_buttons),
    on_message("timeline::Quote", "Quote the selected message"),
    one(
        MESSAGE,
        "Timeline || ThreadPanel",
        "timeline::EditMessage",
        "Edit the selected message",
    ),
    one(
        MESSAGE,
        "Timeline || ThreadPanel || ((Composer && empty) > Input)",
        "composer::EditLast",
        "Edit your latest message here",
    ),
    found_by(
        MESSAGE,
        "Timeline || ThreadPanel",
        "timeline::DeleteMessage",
        "Delete the selected message",
        "remove redact unsend",
    ),
    one(
        MESSAGE,
        "Timeline || ThreadPanel",
        "timeline::CopyText",
        "Copy the selected message's text",
    ),
    each(
        MESSAGE,
        "Timeline || ThreadPanel",
        "timeline::CopyPlain",
        copy_plain,
    ),
    found_by(
        MESSAGE,
        "Timeline || ThreadPanel",
        "timeline::SendAgain",
        "Send again what was not sent",
        "retry resend failed",
    ),
    found_by(
        MESSAGE,
        "Timeline || ThreadPanel",
        "timeline::GiveUp",
        "Give up what was not sent",
        "cancel abort drop failed",
    ),
    one(
        MESSAGE,
        IN_TALK,
        "timeline::Mark",
        "Select the message the keys are on, or unselect it",
    ),
    one(
        MESSAGE,
        IN_TALK,
        "timeline::MarkNext",
        "Select this message and the next one too",
    ),
    one(
        MESSAGE,
        IN_TALK,
        "timeline::MarkPrev",
        "Select this message and the previous one too",
    ),
    one(
        MESSAGE,
        IN_TALK,
        "timeline::MarkAll",
        "Select every message loaded",
    ),
    one(
        MESSAGE,
        IN_TALK,
        "timeline::ClearMarks",
        "Clear the selection of messages",
    ),
    found_by(
        MESSAGE,
        "Timeline || ThreadPanel",
        "timeline::VerifyIdentity",
        "Verify the person whose identity changed",
        "reset key warning again",
    ),
    found_by(
        MESSAGE,
        "Timeline || ThreadPanel",
        "timeline::AcceptIdentity",
        "Take note of a changed identity",
        "reset key warning dismiss go on without verifying accept",
    ),
    found_by(
        MESSAGE,
        "Timeline || ThreadPanel",
        "timeline::BlockIdentity",
        "Block all devices of who changed their identity",
        "reset key warning block person",
    ),
    one(
        MESSAGE,
        "identity_blocking",
        "timeline::ConfirmBlock",
        "Block the people this room asks about",
    ),
    one(
        MESSAGE,
        "identity_blocking",
        "timeline::CancelBlock",
        "Block nobody",
    ),
    on_message("timeline::SelectText", "Select part of the message's text"),
    on_message(
        "timeline::CopyPermalink",
        "Copy a link to the selected message",
    ),
    one(
        MESSAGE,
        IN_MESSAGES,
        "timeline::Forward",
        "Forward the selected message to another room",
    ),
    found_by(
        MESSAGE,
        IN_MESSAGES,
        "media::Open",
        "Open or play what the selected message holds",
        "image file link video sound voice pause",
    ),
    each(MESSAGE, IN_MESSAGES, "media::JumpInSound", jump_in_sound),
    found_by(
        MESSAGE,
        IN_MESSAGES,
        "media::Save",
        "Save the selected message's file",
        "download",
    ),
    found_by(
        MESSAGE,
        IN_MESSAGES,
        "media::ShowDetails",
        "Show or hide the metadata of the selected message's file",
        "exif location gps camera details privacy",
    ),
    found_by(
        MESSAGE,
        IN_MESSAGES,
        "media::HideWarning",
        "Hide the warning about the selected message's file",
        "metadata exif",
    ),
    found_by(
        MESSAGE,
        IN_MESSAGES,
        "media::TellSender",
        "Tell the sender what the selected message's file gives away",
        "metadata exif location warn",
    ),
    found_by(
        GO,
        ANYWHERE,
        "media::ShowExposed",
        "Go to your newest file that gives something away",
        "metadata exif location own privacy",
    ),
    found_by(
        GO,
        ANYWHERE,
        "media::CheckOlderPhotos",
        "Download and check your older photos for what they give away",
        "metadata exif location own privacy pictures scan",
    ),
    found_by(
        GO,
        ANYWHERE,
        "media::StopCheckingPhotos",
        "Stop checking your older photos",
        "metadata exif cancel download pictures scan",
    ),
    one(
        MESSAGE,
        IN_MESSAGES,
        "timeline::OpenLink",
        "Open the selected message's link",
    ),
    found_by(
        MESSAGE,
        IN_MESSAGES,
        "link::AskAgain",
        "Ask which browser again for this room\u{2019}s links",
        "forget remember default choose",
    ),
    found_by(
        SETTINGS,
        ANYWHERE,
        "link::FindBrowsers",
        "Look again for this computer's browsers",
        "links scan installed refresh",
    ),
    found_by(
        SETTINGS,
        ANYWHERE,
        "link::AddBrowser",
        "Add a browser for links",
        "program custom path open",
    ),
    on_message("timeline::ShowImage", "Load the selected message's image"),
    found_by(
        MESSAGE,
        IN_MESSAGES,
        "timeline::PlayImage",
        "Play or pause the selected message's animated image",
        "gif animation sticker",
    ),
    found_by(
        MESSAGE,
        IN_MESSAGES,
        "timeline::LoadReplied",
        "Load the message a reply answers",
        "try again quote",
    ),
    found_by(
        MESSAGE,
        IN_MESSAGES,
        "timeline::LookForKey",
        "Look for the selected message's key in the backup",
        "decrypt encrypted unable recovery",
    ),
    one(
        MESSAGE,
        IN_MESSAGES,
        "timeline::ToggleSpoilers",
        "Reveal or hide the selected message's spoilers",
    ),
    one(
        MESSAGE,
        IN_MESSAGES,
        "timeline::ToggleDetails",
        "Open or close the selected message's details",
    ),
    found_by(
        MESSAGE,
        IN_ROOM,
        "timeline::ToggleFold",
        "Open or close the selected run of changes",
        "fold unfold joins leaves membership state events",
    ),
    one(
        MESSAGE,
        IN_MESSAGES,
        "timeline::ToggleDrawing",
        "Show the code of the selected message's drawings, or the drawings",
    ),
    on_room_message(
        "timeline::SelectThreadRoot",
        "Go to the start of the selected message's thread",
    ),
    one(
        MESSAGE,
        IN_MESSAGES,
        "timeline::GoToReplied",
        "Go to the message the selected one replies to",
    ),
    on_message(
        "timeline::ShowRowNotes",
        "Say when the selected message was sent and what its icons mean",
    ),
    on_message(
        "timeline::ShowReactions",
        "Show who reacted to the selected message",
    ),
    on_message(
        "timeline::ShowEmoji",
        "Show the selected message's emoji large, with their names",
    ),
    on_message(
        "timeline::ShowLinks",
        "Show what the selected message's links name",
    ),
    on_message(
        "timeline::ShowReaders",
        "Show who has read the selected message",
    ),
    on_message(
        "timeline::ViewSource",
        "Show or hide the selected message's source",
    ),
    on_message(
        "timeline::ViewRedactedSource",
        "Show the selected message's source redacted, to copy it for others",
    ),
    one(
        MESSAGE,
        "EventSource",
        "source::ToggleRedacted",
        "Show the source redacted, or as it is",
    ),
    one(
        MESSAGE,
        "EventSource",
        "source::ToggleRealText",
        "Keep the real text in the redacted source, or replace it",
    ),
    one(
        MESSAGE,
        "EventSource",
        "source::ToggleMyAccounts",
        "Say in the redacted source which other people are me, or leave it out",
    ),
    one(
        MESSAGE,
        "Timeline || ThreadPanel || EventSource",
        "timeline::CopySource",
        "Copy the shown source",
    ),
    one(
        ROOM,
        "Timeline || ThreadPanel || (Timeline > Composer > Input) || (ThreadPanel > Composer > Input)",
        "timeline::SelectNewestRow",
        "Go to the newest message",
    ),
    one(
        ROOM,
        IN_TALK,
        "timeline::SelectOldestRow",
        "Go to the oldest loaded message",
    ),
    one(
        ROOM,
        IN_TIMELINE,
        "timeline::GoToUnread",
        "Go to the first unread message",
    ),
    one(
        ROOM,
        "Timeline || ThreadPanel",
        "timeline::ReturnToRow",
        "Go back to the message selected before",
    ),
    one(
        ROOM,
        IN_TIMELINE,
        "timeline::MarkRead",
        "Mark the room read",
    ),
    one(
        ROOM,
        IN_ROOM,
        "timeline::GoToNextMention",
        "Go to the next mention",
    ),
    one(
        ROOM,
        "Timeline || MembersSidebar",
        "timeline::ToggleMembers",
        "Show or hide the member list",
    ),
    one(
        ROOM,
        IN_TIMELINE,
        "timeline::FocusMembers",
        "Go to the member list",
    ),
    one(
        ROOM,
        ANYWHERE,
        "timeline::OpenMembers",
        "Open the members in a tab",
    ),
    found_by(
        ROOM,
        ANYWHERE,
        "timeline::OpenRequests",
        "Show who asks to join",
        "knock request members let in",
    ),
    one(
        ROOM,
        "Timeline || Navigator",
        "invite::Open",
        "Invite someone to this room or space",
    ),
    one(
        ROOM,
        IN_NAVIGATOR,
        "invite::OpenSpace",
        "Invite someone to the space",
    ),
    found_by(
        ROOM,
        BEFORE_JOINING,
        "preview::Open",
        "Preview the room before joining",
        "read messages peek look",
    ),
    found_by(
        ROOM,
        IN_EVENT,
        "preview::Join",
        "Join the previewed room",
        "accept go enter",
    ),
    found_by(
        ROOM,
        IN_EVENT,
        "preview::Reload",
        "Load the previewed room's newest messages again",
        "refresh",
    ),
    one(
        ROOM,
        IN_EVENT,
        "preview::LoadOlder",
        "Load older messages of the previewed room",
    ),
    found_by(
        ROOM,
        NOT_JOINED,
        "room::AcceptInvitation",
        "Accept the invitation",
        "join room",
    ),
    found_by(
        ROOM,
        WAS_PUT_OUT,
        "room::JoinAgain",
        "Join the room again",
        "rejoin removed kicked",
    ),
    found_by(
        ROOM,
        NOT_JOINED,
        "room::DeclineInvitation",
        "Decline the invitation",
        "reject refuse room",
    ),
    found_by(
        ROOM,
        NOT_JOINED,
        "room::DeclineWithReason",
        "Decline the invitation with a reason",
        "reject refuse why room",
    ),
    one(
        ROOM,
        NOT_JOINED,
        "room::WithdrawRequest",
        "Withdraw the request to join",
    ),
    found_by(
        ROOM,
        NOT_JOINED,
        "room::AskToJoin",
        "Ask to join again",
        "knock request",
    ),
    found_by(
        ROOM,
        "Timeline || Navigator",
        "room::Leave",
        "Leave the room",
        "part exit quit space",
    ),
    each(ROOM, IN_TIMELINE, "invite::RetryWithHistory", retry_invite),
    found_by(
        ROOM,
        IN_TIMELINE,
        "share_history::GetMessages",
        "Get the older messages somebody offers",
        "history keys accept",
    ),
    found_by(
        ROOM,
        IN_TIMELINE,
        "share_history::NotNow",
        "Don't get the older messages somebody offers now",
        "history keys decline",
    ),
    found_by(
        ROOM,
        IN_TIMELINE,
        "share_history::ShareMissing",
        "Share older messages with the people you invited",
        "history keys space joined lack",
    ),
    found_by(
        ROOM,
        IN_TIMELINE,
        "share_history::KeepMissing",
        "Don't share older messages with the people you invited",
        "history keys space joined lack",
    ),
    each(ROOM, ANYWHERE, "room::OpenSettings", open_own_settings),
    each(ROOM, ANYWHERE, "room::ResetSettings", reset_own_settings),
    each(
        ROOM,
        IN_TIMELINE,
        "invite::SendWithoutHistory",
        invite_without_history,
    ),
    one(
        ROOM,
        IN_TIMELINE,
        "timeline::ShowPinned",
        "Show or hide the pinned messages",
    ),
    one(
        ROOM,
        IN_TIMELINE,
        "timeline::NextPinned",
        "Select the next pinned message",
    ),
    one(
        ROOM,
        IN_TIMELINE,
        "timeline::PrevPinned",
        "Select the previous pinned message",
    ),
    one(
        ROOM,
        IN_TIMELINE,
        "timeline::GoToPinned",
        "Go to the selected pinned message",
    ),
    one(
        ROOM,
        ANYWHERE,
        "search::InRoom",
        "Search the messages of this room",
    ),
    one(ROOM, ANYWHERE, "room_info::Open", "Show room info"),
    found_by(
        ROOM,
        ANYWHERE,
        "network_map::ShowRoom",
        "Show this room in the network map",
        "graph space",
    ),
    found_by(
        MEMBERS,
        ANYWHERE,
        "network_map::ShowPerson",
        "Show this person in the network map",
        "graph member sender",
    ),
    found_by(
        ROOM,
        IN_TIMELINE,
        "timeline::ShowTopic",
        "Show or close the whole topic",
        "description about",
    ),
    found_by(
        ROOM,
        ANYWHERE,
        "topic::Edit",
        "Change the topic",
        "description about markdown",
    ),
    one(ROOM, ANYWHERE, "topic::OpenLink", "Open the topic's link"),
    one(
        ROOM,
        ANYWHERE,
        "topic::ToggleSpoilers",
        "Reveal or hide the topic's spoilers",
    ),
    one(
        ROOM,
        IN_ROOM_INFO,
        "room_info::GoTo",
        "Go to the room or space",
    ),
    one(
        ROOM,
        IN_ROOM_INFO,
        "room_info::CopyAddress",
        "Copy the room's address",
    ),
    one(
        ROOM,
        IN_ROOM_INFO,
        "room_info::CopyId",
        "Copy the room's ID",
    ),
    one(
        ROOM,
        IN_ROOM_INFO,
        "room_info::ExportKeys",
        "Export the room's message keys to a file",
    ),
    each(ROOM, ANYWHERE, "navigator::RevealFocused", reveal_room),
    one(
        MESSAGE,
        "(Timeline || ThreadPanel) && confirming",
        "pooled_row::OpenInDecrypter",
        "Open the room as the account that decrypted the message",
    ),
    one(
        MESSAGE,
        IN_TALK,
        "timeline::RemoveSender",
        "Remove the message's sender from the room",
    ),
    one(
        MESSAGE,
        IN_TALK,
        "timeline::BanSender",
        "Ban the message's sender from the room",
    ),
    // The search.
    one(
        SEARCH,
        ANYWHERE,
        "search::InAccount",
        "Search the messages of every room",
    ),
    one(
        SEARCH,
        ANYWHERE,
        "search::InAllAccounts",
        "Search the messages of all your accounts",
    ),
    one(
        SEARCH,
        IN_SEARCH,
        "search::Open",
        "Go to the selected message",
    ),
    one(SEARCH, IN_SEARCH, "search::FocusField", "Type a new search"),
    one(
        SEARCH,
        "MessageSearch || (SearchField > Input)",
        "search::ToggleScope",
        "Search this room, this account or all accounts",
    ),
    one(
        SEARCH,
        IN_SEARCH,
        "search::NextAccount",
        "Open the selected message as another account",
    ),
    one(
        SEARCH,
        IN_SEARCH,
        "search::LoadOlder",
        "Load older messages and search them",
    ),
    one(
        SEARCH,
        "(MessageSearch && depth_asking) || (SearchField && depth_asking > Input)",
        "search::NextDepth",
        "Pick how far back to fetch old messages",
    ),
    one(
        SEARCH,
        "(MessageSearch && depth_asking) || (SearchField && depth_asking > Input)",
        "search::StartFetching",
        "Fetch old messages as far back as picked",
    ),
    one(
        SEARCH,
        IN_SEARCH,
        "search::SelectFirst",
        "Select the newest message found",
    ),
    one(
        SEARCH,
        IN_SEARCH,
        "search::SelectLast",
        "Select the oldest message shown",
    ),
    // The member list.
    one(
        MEMBERS,
        IN_NAVIGATOR,
        "timeline::OpenSpaceMembers",
        "Show the space's members",
    ),
    one(
        MEMBERS,
        IN_MEMBERS,
        "members::OpenChat",
        "Message the selected member",
    ),
    one(
        MEMBERS,
        IN_MEMBERS,
        "members::RequestVerification",
        "Ask the selected member to verify",
    ),
    one(
        MEMBERS,
        IN_MEMBERS,
        "members::FocusFilter",
        "Filter the members",
    ),
    one(
        MEMBERS,
        IN_MEMBERS,
        "members::NextMembership",
        "Show the next kind of member: joined, invited, asking to join, left, banned",
    ),
    one(
        MEMBERS,
        IN_MEMBERS,
        "members::PrevMembership",
        "Show the previous kind of member",
    ),
    one(
        MEMBERS,
        IN_MEMBERS,
        "members::Refresh",
        "Reload the members",
    ),
    one(
        MEMBERS,
        IN_MEMBERS,
        "members::Mark",
        "Select the member the keys are on, or unselect them",
    ),
    one(
        MEMBERS,
        IN_MEMBERS,
        "members::MarkNext",
        "Select this member and the next one too",
    ),
    one(
        MEMBERS,
        IN_MEMBERS,
        "members::MarkPrev",
        "Select this member and the previous one too",
    ),
    one(
        MEMBERS,
        IN_MEMBERS,
        "members::MarkAll",
        "Select every member shown",
    ),
    one(
        MEMBERS,
        IN_MEMBERS,
        "members::ClearMarks",
        "Clear the selection of members",
    ),
    one(
        MEMBERS,
        IN_MEMBERS,
        "members::LetIn",
        "Let in or invite the selected people",
    ),
    one(
        MEMBERS,
        IN_MEMBERS,
        "members::SetRole",
        "Change the role of the selected members",
    ),
    one(
        MEMBERS,
        IN_MEMBERS,
        "members::Remove",
        "Remove the selected members",
    ),
    one(
        MEMBERS,
        IN_MEMBERS,
        "members::Ban",
        "Ban the selected members",
    ),
    one(
        MEMBERS,
        IN_MEMBERS,
        "members::Unban",
        "Lift the ban of the selected people",
    ),
    // What a room or a space is set to.
    one(ROOM, ANYWHERE, "manage::Open", "Manage the room in focus"),
    one(
        ROOM,
        ANYWHERE,
        "manage::OpenSpace",
        "Manage the space the navigator shows",
    ),
    one(
        ROOM,
        IN_MANAGE,
        "manage::Save",
        "Save the changes of the room",
    ),
    one(
        ROOM,
        IN_MANAGE,
        "manage::Discard",
        "Drop the changes of the room",
    ),
    one(
        ROOM,
        IN_MANAGE,
        "manage::Revert",
        "Take the selected line's change back",
    ),
    one(
        ROOM,
        IN_MANAGE,
        "manage::TakeOff",
        "Take the selected address, entry or picture away, or keep the server out",
    ),
    one(
        ROOM,
        IN_MANAGE,
        "manage::SetPicture",
        "Choose a picture for this room",
    ),
    one(
        ROOM,
        IN_MANAGE,
        "manage::ResendState",
        "Send the room's encrypted name and topic again",
    ),
    one(
        ROOM,
        IN_MANAGE,
        "manage::Upgrade",
        "Upgrade the room to a newer version",
    ),
    one(
        ROOM,
        ANYWHERE,
        "timeline::GoToNewRoom",
        "Go to the room that replaced this one",
    ),
    one(
        ROOM,
        ANYWHERE,
        "timeline::GoToOldRoom",
        "Go to the room that this one replaced",
    ),
    one(
        ROOM,
        IN_MANAGE,
        "manage::Refresh",
        "Read the room's settings again",
    ),
    // The page that sets several rooms together.
    one(
        ROOM,
        IN_SEVERAL,
        "several::OtherSide",
        "Show what everyone in the rooms sees, or what is for you alone",
    ),
    one(
        ROOM,
        IN_SEVERAL,
        "several::ShowRooms",
        "Show which rooms have which value",
    ),
    one(
        ROOM,
        IN_SEVERAL,
        "several::Undo",
        "Leave the rooms as they are in the selected line",
    ),
    one(
        ROOM,
        IN_SEVERAL,
        "several::Discard",
        "Leave the rooms as they are in every line",
    ),
    one(
        ROOM,
        IN_SEVERAL,
        "several::Review",
        "Review the changes for several rooms",
    ),
    one(
        ROOM,
        IN_SEVERAL,
        "several::GroupByRoom",
        "List the changes by room or by setting",
    ),
    one(ROOM, IN_SEVERAL, "several::Make", "Make the changes listed"),
    one(
        ROOM,
        IN_SEVERAL,
        "several::Back",
        "Go back from the list of changes, or stop making them",
    ),
    // The person view.
    found_by(
        MEMBERS,
        ANYWHERE,
        "person::Open",
        "Show profile",
        "person user who info",
    ),
    found_by(
        MEMBERS,
        ANYWHERE,
        "person::OpenRight",
        "Show profile in a split at the right",
        "person user who info",
    ),
    one(
        MEMBERS,
        IN_PERSON,
        "person::Refresh",
        "Load this profile again",
    ),
    one(
        MEMBERS,
        IN_PERSON,
        "person::ViewPicture",
        "Open this person's picture",
    ),
    one(
        MEMBERS,
        IN_PERSON,
        "person::LoadBanner",
        "Load this person's banner",
    ),
    one(
        MEMBERS,
        IN_PERSON,
        "person::CopyId",
        "Copy this person's user ID",
    ),
    one(
        MEMBERS,
        IN_PERSON,
        "person::Message",
        "Open the direct chat with this person",
    ),
    one(MEMBERS, IN_PERSON, "person::Verify", "Verify this person"),
    found_by(
        MEMBERS,
        "Timeline || ThreadPanel || Members || Person",
        "share_history::Open",
        "Share the room's older messages with this person",
        "sharehistory history keys past",
    ),
    one(
        MEMBERS,
        IN_PERSON,
        "person::CheckDevices",
        "Ask for this person's devices",
    ),
    one(
        MEMBERS,
        IN_PERSON,
        "person::ToggleDevices",
        "Show all or fewer of this person's devices",
    ),
    one(
        MEMBERS,
        IN_PERSON,
        "person::ToggleRooms",
        "Show all or fewer of the rooms you share",
    ),
    one(
        MEMBERS,
        IN_PERSON,
        "person::ToggleFields",
        "Show or hide this profile's other fields",
    ),
    one(
        MEMBERS,
        IN_PERSON,
        "person::SelectNextRoom",
        "Select the next room you share",
    ),
    one(
        MEMBERS,
        IN_PERSON,
        "person::SelectPreviousRoom",
        "Select the previous room you share",
    ),
    one(
        MEMBERS,
        IN_PERSON,
        "person::OpenRoom",
        "Open the selected room you share",
    ),
    one(
        MEMBERS,
        IN_PERSON,
        "person::NextAccount",
        "Open the selected room as another account",
    ),
    one(
        MEMBERS,
        "Person && chat_asking",
        "person::StartChat",
        "Start the direct chat",
    ),
    one(
        MEMBERS,
        "Person && chat_asking",
        "person::CancelChat",
        "Do not start the direct chat",
    ),
    one(
        MEMBERS,
        IN_PERSON,
        "person::SelectNextDevice",
        "Select this person's next device",
    ),
    one(
        MEMBERS,
        IN_PERSON,
        "person::SelectPreviousDevice",
        "Select this person's previous device",
    ),
    one(
        MEMBERS,
        IN_PERSON,
        "person::BlockDevice",
        "Block the selected device, or lift its block",
    ),
    one(
        MEMBERS,
        IN_PERSON,
        "person::BlockPerson",
        "Block all of this person's devices, or lift the block",
    ),
    one(
        MEMBERS,
        "Person && block_asking",
        "person::BlockHere",
        "Block or unblock what is asked about, for this account",
    ),
    one(
        MEMBERS,
        "Person && block_asking",
        "person::BlockForAll",
        "Block or unblock the device for all of your accounts",
    ),
    one(
        MEMBERS,
        "Person && block_asking",
        "person::BlockForOthers",
        "Do the reverse for your other accounts alone",
    ),
    one(
        MEMBERS,
        "Person && block_asking",
        "person::CancelBlock",
        "Leave what is asked about as it is",
    ),
    // The navigator.
    each(NAVIGATOR, ANYWHERE, "navigator::SetSort", room_orders),
    one(
        NAVIGATOR,
        ANYWHERE,
        "navigator::UseUsualOrder",
        "Sort this space in the usual order again",
    ),
    each(NAVIGATOR, ANYWHERE, "navigator::SetRows", room_rows),
    each(NAVIGATOR, ANYWHERE, "navigator::MoveSpaceUp", space_up),
    each(NAVIGATOR, ANYWHERE, "navigator::MoveSpaceDown", space_down),
    each(NAVIGATOR, ANYWHERE, "navigator::UnpinSpace", space_off),
    each(NAVIGATOR, ANYWHERE, "navigator::PinSpace", space_on),
    each(
        NAVIGATOR,
        ANYWHERE,
        "navigator::MoveAccountLeft",
        account_left,
    ),
    each(
        NAVIGATOR,
        ANYWHERE,
        "navigator::MoveAccountRight",
        account_right,
    ),
    each(
        NAVIGATOR,
        ANYWHERE,
        "navigator::ToggleAccountRail",
        account_rail,
    ),
    each(NAVIGATOR, ANYWHERE, "navigator::ToggleFollow", follow_open),
    one(
        NAVIGATOR,
        IN_NAVIGATOR,
        "navigator::Preview",
        "Preview the selected room",
    ),
    one(
        NAVIGATOR,
        IN_NAVIGATOR,
        "navigator::ShowLatest",
        "Show the selected room's latest message, or hide it",
    ),
    one(
        NAVIGATOR,
        IN_NAVIGATOR,
        "navigator::Write",
        "Write in the selected room",
    ),
    each(
        NAVIGATOR,
        ANYWHERE,
        "navigator::OpenMessages",
        space_messages,
    ),
    one(
        NAVIGATOR,
        IN_NAVIGATOR,
        "navigator::OpenRight",
        "Open the selected room in a split to the right",
    ),
    one(
        NAVIGATOR,
        IN_NAVIGATOR,
        "navigator::OpenBelow",
        "Open the selected room in a split below",
    ),
    one(
        NAVIGATOR,
        IN_NAVIGATOR,
        "navigator::ToggleFold",
        "Fold or unfold the selected space",
    ),
    one(
        NAVIGATOR,
        IN_NAVIGATOR,
        "navigator::Mark",
        "Select the room or space the keys are on, or unselect it",
    ),
    one(
        NAVIGATOR,
        IN_NAVIGATOR,
        "navigator::MarkNext",
        "Select this room and the next one too",
    ),
    one(
        NAVIGATOR,
        IN_NAVIGATOR,
        "navigator::MarkPrev",
        "Select this room and the previous one too",
    ),
    one(
        NAVIGATOR,
        IN_NAVIGATOR,
        "navigator::MarkAll",
        "Select every room the navigator lists",
    ),
    one(
        NAVIGATOR,
        IN_NAVIGATOR,
        "navigator::ClearMarks",
        "Clear the selection of rooms",
    ),
    one(
        NAVIGATOR,
        IN_NAVIGATOR,
        "navigator::MarkSpace",
        "Select the space the navigator shows, or unselect it",
    ),
    one(
        NAVIGATOR,
        IN_NAVIGATOR,
        "navigator::MarkRoomsUnder",
        "Select every room in the selected space",
    ),
    one(
        NAVIGATOR,
        IN_NAVIGATOR,
        "navigator::MarkSpaceRooms",
        "Select every room in the space the navigator shows",
    ),
    one(
        NAVIGATOR,
        IN_NAVIGATOR,
        "navigator::OpenMarked",
        "Open the selected rooms in tabs",
    ),
    one(
        NAVIGATOR,
        IN_NAVIGATOR,
        "navigator::ReadMarked",
        "Mark the selected rooms read",
    ),
    one(
        NAVIGATOR,
        IN_NAVIGATOR,
        "room::LeaveSpace",
        "Leave the space the navigator shows",
    ),
    one(
        NAVIGATOR,
        "NavigatorFilter",
        "navigator::LeaveFilter",
        "Keep the filter and go back to the rooms",
    ),
    // One account, from anywhere.
    each(ACCOUNTS, ANYWHERE, "account::TorCircuit", circuits),
    each(ACCOUNTS, ANYWHERE, "account::NewTorCircuit", new_circuits),
    each(ACCOUNTS, ANYWHERE, "account::NewExit", new_exits),
    found_by(
        ACCOUNTS,
        ANYWHERE,
        "vpn_exits::Open",
        "VPN exits: lists of Mullvad, IVPN and your own",
        "proxy socks fetch country location",
    ),
    each(ACCOUNTS, ANYWHERE, "account::Pause", pauses),
    each(ACCOUNTS, ANYWHERE, "account::Resume", resumes),
    each(ACCOUNTS, ANYWHERE, "account::Connection", connections),
    each(ACCOUNTS, ANYWHERE, "account::Devices", devices),
    each(ACCOUNTS, ANYWHERE, "account::Remove", removals),
    one(
        ACCOUNTS,
        ANYWHERE,
        "account::ConnectAsBefore",
        "Connect the account as before",
    ),
    // The account manager.
    found_by(
        ACCOUNTS,
        IN_ACCOUNTS,
        "account::ToggleCircuitAddresses",
        "Show or hide the IP addresses of the Tor circuit's relays",
        "reveal network country relay exit guard",
    ),
    found_by(
        ACCOUNTS,
        IN_ACCOUNTS,
        "account_manager::RenameDevice",
        "Rename the selected account's device",
        "remove clear blank name",
    ),
    found_by(
        ACCOUNTS,
        IN_ACCOUNTS,
        "account::Deactivate",
        "Deactivate the selected account on its homeserver, for good",
        "delete close",
    ),
    // The lists of VPN exits.
    one(
        ACCOUNTS,
        IN_EXITS,
        "vpn_exits::FetchMullvad",
        "Get Mullvad's list of exits through the VPN",
    ),
    one(
        ACCOUNTS,
        IN_EXITS,
        "vpn_exits::FetchIvpn",
        "Get IVPN's list of exits through the VPN",
    ),
    one(
        ACCOUNTS,
        IN_EXITS,
        "vpn_exits::LoadFile",
        "Load your own list of exits from a file",
    ),
    one(
        ACCOUNTS,
        IN_EXITS,
        "vpn_exits::ForgetMullvad",
        "Forget Mullvad's list of exits",
    ),
    one(
        ACCOUNTS,
        IN_EXITS,
        "vpn_exits::ForgetIvpn",
        "Forget IVPN's list of exits",
    ),
    one(
        ACCOUNTS,
        IN_EXITS,
        "vpn_exits::ForgetOwn",
        "Forget your own list of exits",
    ),
    // The devices of an account.
    found_by(
        ACCOUNTS,
        IN_DEVICES,
        "account_devices::Rename",
        "Rename the selected device",
        "session remove clear blank name",
    ),
    found_by(
        ACCOUNTS,
        IN_DEVICES,
        "account_devices::SignOut",
        "Sign out the selected device",
        "log out session remove",
    ),
    found_by(
        ACCOUNTS,
        IN_DEVICES,
        "account_devices::SignOutOthers",
        "Sign out all other devices",
        "log out sessions everywhere remove",
    ),
    found_by(
        ACCOUNTS,
        IN_DEVICES,
        "account_devices::ManageOnPage",
        "Sign out devices on the homeserver's page",
        "log out session remove",
    ),
    one(
        ACCOUNTS,
        IN_DEVICES,
        "account_devices::Refresh",
        "Ask for the devices again",
    ),
    one(
        ACCOUNTS,
        IN_DEVICES,
        "account_devices::ToggleAddresses",
        "Show or hide the devices' IP addresses",
    ),
    one(
        ACCOUNTS,
        IN_DEVICES,
        "account_devices::OpenPage",
        "Open the homeserver's page in the browser",
    ),
    one(
        ACCOUNTS,
        IN_DEVICES,
        "account_devices::CopyPage",
        "Copy the link to the homeserver's page",
    ),
    one(
        ACCOUNTS,
        IN_ACCOUNTS,
        "account_manager::ForgetAccount",
        "Remove the selected account without signing out",
    ),
    // The verification panel.
    one(
        VERIFICATION,
        IN_VERIFICATION,
        "verification::VerifyDevice",
        "Verify this device with another one",
    ),
    found_by(
        VERIFICATION,
        IN_VERIFICATION,
        "verification::NoteIdentity",
        "Take note that this account's identity was replaced",
        "reset it was me dismiss",
    ),
    one(
        VERIFICATION,
        IN_VERIFICATION,
        "verification::EnterRecoveryKey",
        "Verify this device with a recovery key",
    ),
    one(
        VERIFICATION,
        IN_VERIFICATION,
        "verification::SetUpRecovery",
        "Set up recovery",
    ),
    one(
        VERIFICATION,
        IN_VERIFICATION,
        "verification::RenewRecoveryKey",
        "Make a new recovery key",
    ),
    found_by(
        VERIFICATION,
        IN_VERIFICATION,
        "verification::ExportKeys",
        "Export this account's message keys to a file",
        "room keys save backup e2e",
    ),
    found_by(
        VERIFICATION,
        IN_VERIFICATION,
        "verification::ImportKeys",
        "Import message keys from a file",
        "room keys load restore e2e",
    ),
    one(
        VERIFICATION,
        IN_VERIFICATION,
        "verification::ResetIdentity",
        "Reset this account's identity",
    ),
    one(
        VERIFICATION,
        "Verification && reset_approval",
        "verification::OpenApproval",
        "Open the page that approves the reset",
    ),
    one(
        VERIFICATION,
        "Verification && reset_approval",
        "verification::CopyApproval",
        "Copy the link that approves the reset",
    ),
    one(
        VERIFICATION,
        IN_VERIFICATION,
        "verification::Accept",
        "Accept the selected request",
    ),
    one(
        VERIFICATION,
        IN_VERIFICATION,
        "verification::StartSas",
        "Compare emoji for the selected request",
    ),
    one(
        VERIFICATION,
        IN_VERIFICATION,
        "verification::AcceptSas",
        "Accept comparing emoji",
    ),
    one(
        VERIFICATION,
        IN_VERIFICATION,
        "verification::Confirm",
        "Confirm that the emoji match",
    ),
    one(
        VERIFICATION,
        IN_VERIFICATION,
        "verification::Cancel",
        "Cancel the selected verification",
    ),
    one(
        VERIFICATION,
        "Verification && key_shown",
        "verification::CopyRecoveryKey",
        "Copy the recovery key",
    ),
    one(
        VERIFICATION,
        "Verification && key_shown",
        "verification::DismissRecoveryKey",
        "Stop showing the recovery key, once it is saved",
    ),
    // The settings editor.
    one(
        SETTINGS,
        IN_SETTINGS,
        "settings_editor::FocusSearch",
        "Search the settings",
    ),
    one(
        SETTINGS,
        IN_SETTINGS,
        "settings_editor::Reset",
        "Reset the selected setting here",
    ),
    one(
        SETTINGS,
        IN_SETTINGS,
        "settings_editor::CopyLink",
        "Copy a link to the selected setting",
    ),
    one(
        SETTINGS,
        IN_SETTINGS,
        "settings_editor::FoldArea",
        "Fold or unfold the area of this section in the list of sections",
    ),
    one(
        SETTINGS,
        IN_SETTINGS,
        "settings_editor::FoldAreas",
        "Fold every area in the list of sections, or unfold them all",
    ),
    one(
        SETTINGS,
        IN_SETTINGS,
        "settings_editor::NextTarget",
        "Edit the next, narrower scope",
    ),
    one(
        SETTINGS,
        IN_SETTINGS,
        "settings_editor::PrevTarget",
        "Edit the previous, broader scope",
    ),
    found_by(
        SETTINGS,
        ANYWHERE,
        "settings_editor::OpenFile",
        "Edit the settings file",
        "open config configuration toml jsonc yaml text editor",
    ),
    found_by(
        SETTINGS,
        IN_TEXT,
        "settings_editor::FinishText",
        "Finish editing settings as text",
        "done close delete file text editor",
    ),
    found_by(
        SETTINGS,
        IN_TEXT,
        "settings_editor::DiscardText",
        "Discard settings edited as text",
        "cancel give up mistakes file text editor",
    ),
    found_by(
        SETTINGS,
        ANYWHERE,
        "keymap::OpenFile",
        "Edit keyboard shortcuts",
        "open keymap keybindings keys hotkeys file text editor",
    ),
    found_by(
        SETTINGS,
        ANYWHERE,
        "keymap::Reload",
        "Read the keyboard shortcuts file again",
        "reload keymap keybindings keys hotkeys",
    ),
    one(
        SETTINGS,
        ANYWHERE,
        "workspace::DiscardUnreadRoomSettings",
        "Discard unread room settings",
    ),
    one(
        SETTINGS,
        ANYWHERE,
        "workspace::DiscardUnreadAccountSettings",
        "Discard unread account settings",
    ),
    // The log viewer.
    one(LOG, IN_LOG, "log::FocusFilter", "Filter the log"),
    each(LOG, IN_LOG, "log::SetLevel", log_levels),
    one(
        LOG,
        IN_LOG,
        "log::ToggleFollow",
        "Follow the newest record, or stop",
    ),
    one(
        LOG,
        IN_LOG,
        "log::FilterFocusedAccount",
        "Keep only the records of the account used last",
    ),
    one(
        LOG,
        IN_LOG,
        "log::CopySelected",
        "Copy the selected records",
    ),
    one(
        LOG,
        IN_LOG,
        "log::CopySelectedRedacted",
        "Copy the selected records, redacted",
    ),
    one(LOG, IN_LOG, "log::SelectAll", "Select every shown record"),
    one(
        LOG,
        IN_LOG,
        "log::SelectRange",
        "Start or end a range of records",
    ),
    one(
        LOG,
        IN_LOG,
        "log::Mark",
        "Mark the record, or take its mark off",
    ),
    one(
        LOG,
        IN_LOG,
        "log::ClearMarks",
        "Take every mark off the records",
    ),
    each(LOG, IN_LOG, "log::SortBy", log_columns),
    one(LOG, IN_LOG, "log::ReverseSort", "Reverse the log's order"),
    one(
        LOG,
        IN_LOG,
        "log::EditSessionFilter",
        "Change what is logged until Kyubi exits",
    ),
    one(
        LOG,
        IN_LOG,
        "log::ResetSessionFilter",
        "Log what this run started with again",
    ),
    // The layout.
    one(LAYOUT, ANYWHERE, "tab_group::Close", "Close this tab"),
    one(
        LAYOUT,
        ANYWHERE,
        "workspace::ReopenClosed",
        "Reopen the last closed tab",
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "tab_group::CloseOtherTabs",
        "Close the other tabs of this group",
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "tab_group::ListTabs",
        "List the tabs of this group",
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "panel::KeepOpen",
        "Keep this preview open",
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "panel::TogglePin",
        "Pin or unpin this tab",
    ),
    one(LAYOUT, ANYWHERE, "workspace::JumpBack", "Go back"),
    one(LAYOUT, ANYWHERE, "workspace::JumpForward", "Go forward"),
    each(LAYOUT, ANYWHERE, "tab_group::ActivateTab", go_to_tabs),
    each(LAYOUT, ANYWHERE, "workspace::FocusGroup", go_to_groups),
    each(LAYOUT, ANYWHERE, "workspace::FocusDock", go_to_docks),
    one(LAYOUT, ANYWHERE, "tab_group::SplitDown", "Split below"),
    one(
        LAYOUT,
        ANYWHERE,
        "tab_group::SplitOutDown",
        "Move this tab into a split below",
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "tab_group::SplitOutRight",
        "Move this tab into a split to the right",
    ),
    one(LAYOUT, ANYWHERE, "tab_group::SplitRight", "Split right"),
    one(
        LAYOUT,
        ANYWHERE,
        "tab_group::ToggleZoom",
        "Maximize this group, or restore it",
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "tab_group::CloseGroup",
        "Close this group and its tabs",
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "tab_group::CloseOthers",
        "Close every other group",
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "tab_group::Merge",
        "Merge this group into the previous one",
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "tab_group::Equalize",
        "Make the splits equal",
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "tab_group::Wider",
        "Make this group wider",
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "tab_group::Narrower",
        "Make this group narrower",
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "tab_group::Taller",
        "Make this group taller",
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "tab_group::Shorter",
        "Make this group shorter",
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "tab_group::Collapse",
        "Collapse this group",
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "tab_group::Restore",
        "Expand this group again",
    ),
    each(LAYOUT, ANYWHERE, "tab_group::MovePanel", move_panel),
    each(LAYOUT, ANYWHERE, "tab_group::MoveGroup", move_group),
    each(LAYOUT, ANYWHERE, "workspace::MoveToRegion", move_to_region),
    each(
        LAYOUT,
        ANYWHERE,
        "workspace::MoveGroupToRegion",
        move_group_to_region,
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "tab_group::SwapNext",
        "Swap this group with the next",
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "tab_group::FlipAxis",
        "Turn this split the other way",
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "tab_group::RotateForward",
        "Rotate the groups forward",
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "tab_group::RotateBack",
        "Rotate the groups back",
    ),
    each(
        LAYOUT,
        ANYWHERE,
        "workspace::ToggleDockAutoHide",
        auto_hide_docks,
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "hint::StartSplit",
        "Press something by its label, opening it in a split",
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "link::SetTarget",
        "Choose the group this panel opens things in",
    ),
    one(
        LAYOUT,
        ANYWHERE,
        "link::ToggleFilter",
        "Have this panel filter another, or stop",
    ),
    each(LAYOUT, ANYWHERE, "workspace::OpenLayout", open_layouts),
    each(LAYOUT, ANYWHERE, "workspace::SaveLayout", save_layout),
    one(
        LAYOUT,
        ANYWHERE,
        "workspace::ResetLayout",
        "Reset the layout",
    ),
];

/// The jumps in the sound that plays in a message.
fn jump_in_sound(_: &Offer) -> Vec<Filled> {
    [
        (-5, "Jump 5 seconds back in the sound"),
        (5, "Jump 5 seconds on in the sound"),
    ]
    .into_iter()
    .map(|(seconds, title)| {
        let jump = crate::workspace::media_actions::JumpInSound { seconds };
        filled(jump, title.to_owned())
    })
    .collect()
}

/// Words for the actions that a sequence of keys runs and that no row
/// above names with its arguments, or only by what a setting says now: the
/// which-key overlay's.
const BY_KEYS: &[(&str, &str)] = &[
    ("event::SelectOldestRow", "Go to the oldest loaded message"),
    ("log::SelectFirst", "Go to the first entry"),
    ("navigator::NextSort", "Put the rooms in the next order"),
    ("notifications::SelectFirst", "Go to the first notification"),
    (
        "navigator::ToggleFollow",
        "Always show the open room, or stop that",
    ),
    ("tasks::SelectFirst", "Go to the first task"),
    ("navigator::ToggleRows", "Show or hide the latest messages"),
    (
        "navigator::ToggleAccountRail",
        "Put the account rail at the other end",
    ),
    ("privacy::SelectFirst", "Go to the first finding"),
    ("settings_editor::SelectFirst", "Go to the first setting"),
    ("theme_editor::SelectFirst", "Go to the first value"),
    ("source::ScrollToTop", "Go to the top"),
    ("media_viewer::Top", "Go to the top"),
    ("timeline::PressButton", "Press a button of the message"),
    ("tab_group::FocusDown", "Go to the group below"),
    ("tab_group::FocusLeft", "Go to the group on the left"),
    ("tab_group::FocusNext", "Go to the next group"),
    ("tab_group::FocusPrev", "Go to the previous group"),
    ("tab_group::FocusPreviousGroup", "Go back to the last group"),
    ("tab_group::FocusRight", "Go to the group on the right"),
    ("tab_group::FocusUp", "Go to the group above"),
    ("tab_group::NextTab", "Go to the next tab"),
    ("tab_group::LastTab", "Go to the last tab"),
    ("tab_group::PrevTab", "Go to the previous tab"),
    (
        "tab_group::ToggleDockFocus",
        "Go to the dock used last, or back",
    ),
    // The other docks have entries of their own.
    ("workspace::FocusDock", "Go to the navigator"),
    ("workspace::OpenLayout", "Choose a layout"),
];

/// What `action`, with its arguments, does in plain words: the palette's
/// where it offers just this, else what [`BY_KEYS`] says.
pub(crate) fn words_for(action: &dyn Action) -> Option<String> {
    let rows = ROWS.iter().filter(|row| row.name == action.name());
    rows.map(|row| match row.entry {
        Entry::One(title, _) | Entry::OnMessage((title, _)) => Some(title.to_owned()),
        Entry::Each(fill) => fill(&Offer::everything())
            .into_iter()
            .find(|filled| filled.action.partial_eq(action))
            .map(|filled| filled.title.label),
    })
    .find_map(|title| title)
    .or_else(|| {
        let mut said = BY_KEYS.iter();
        said.find(|(name, _)| *name == action.name())
            .map(|(_, title)| (*title).to_owned())
    })
}

fn filled(action: impl Action, title: impl Into<String>) -> Filled {
    Filled {
        action: Box::new(action),
        title: Text::from(title.into()),
        by_place: false,
    }
}

/// As [`filled`], of the account or tab at a place, with a title that names
/// it: `verb`, then `name` as each reader knows it (D96).
fn naming(action: impl Action, verb: &str, name: &Text) -> Filled {
    let title = Text {
        drawn: format!("{verb} {}", name.drawn),
        label: format!("{verb} {}", name.label),
    };
    Filled {
        action: Box::new(action),
        title,
        by_place: true,
    }
}

/// A dock, in words. The left one is the navigator's (D94).
fn dock_words(side: Side) -> &'static str {
    match side {
        Side::Left => "the navigator",
        Side::Right => "the right dock",
        Side::Bottom => "the bottom dock",
    }
}

/// Of all the keys that `vim::Press` can press, the one that is of use by
/// itself: the others are quicker pressed than searched for.
fn leave_mode(_: &Offer) -> Vec<Filled> {
    let keys = "escape".to_owned();
    vec![filled(
        crate::workspace::vim_actions::Press { keys },
        "Leave Vim's Insert mode, or the message field",
    )]
}

fn toggle_docks(offer: &Offer) -> Vec<Filled> {
    let title = |side| format!("Show or hide {}", dock_words(side));
    let docks = offer.docks.iter().copied();
    docks
        .map(|side| filled(actions::ToggleDock { side }, title(side)))
        .collect()
}

/// The left dock is `workspace::OpenNavigator`'s.
fn go_to_docks(offer: &Offer) -> Vec<Filled> {
    let docks = offer.docks.iter().copied().filter(|d| *d != Side::Left);
    docks
        .map(|side| {
            let title = format!("Go to {}", dock_words(side));
            filled(actions::FocusDock { side }, title)
        })
        .collect()
}

fn auto_hide_docks(offer: &Offer) -> Vec<Filled> {
    let docks = offer.docks.iter().copied();
    docks
        .map(|side| {
            let title = format!("Hide {} while it is not used, or stop", dock_words(side));
            filled(actions::ToggleDockAutoHide { side }, title)
        })
        .collect()
}

fn do_not_disturb(_: &Offer) -> Vec<Filled> {
    [
        (None, "Turn do not disturb on or off"),
        (Some(30), "Do not disturb for 30 minutes"),
        (Some(60), "Do not disturb for an hour"),
        (Some(8 * 60), "Do not disturb for 8 hours"),
    ]
    .into_iter()
    .map(|(minutes, title)| filled(DoNotDisturb { minutes }, title))
    .collect()
}

fn status_parts(offer: &Offer) -> Vec<Filled> {
    use status_bar::Part;
    Part::ALL
        .into_iter()
        .map(|part| {
            let (_, _, title) = part.words(part.is_on(&offer.status_bar));
            filled(status_bar::Toggle { part }, title)
        })
        .collect()
}

fn mute(offer: &Offer) -> Vec<Filled> {
    let room = offer
        .mutable
        .then(|| filled(Mute::default(), "Mute this room for a while"));
    let unmuted = |account: &usize| !offer.muted_accounts.contains(account);
    let accounts = offer.accounts.iter().filter(|(a, _)| unmuted(a));
    room.into_iter()
        .chain(accounts.map(|(account, name)| {
            let mute = Mute {
                account: Some(*account),
                length: None,
            };
            naming(mute, "Mute for a while all of", name)
        }))
        .collect()
}

fn unmute(offer: &Offer) -> Vec<Filled> {
    let room = offer
        .muted
        .then(|| filled(Unmute::default(), "Take the mute off this room"));
    let muted = |account: &usize| offer.muted_accounts.contains(account);
    let accounts = offer.accounts.iter().filter(|(a, _)| muted(a));
    room.into_iter()
        .chain(accounts.map(|(account, name)| {
            let account = Some(*account);
            naming(Unmute { account }, "Take the mute off", name)
        }))
        .collect()
}

fn why(offer: &Offer) -> Vec<Filled> {
    let message = offer
        .message
        .then(|| filled(Why::default(), "Did this message notify, and why?"));
    let room = offer
        .mutable
        .then(|| filled(Why { room: true }, "Does this room notify, and why?"));
    message.into_iter().chain(room).collect()
}

fn copy_plain(offer: &Offer) -> Vec<Filled> {
    let copy = || {
        filled(
            CopyPlain { message: true },
            "Copy the selected message as plain text",
        )
    };
    offer.message.then(copy).into_iter().collect()
}

fn levels(offer: &Offer) -> Vec<Filled> {
    let room = offer
        .mutable
        .then(|| filled(Levels::default(), "Notifications in this room"));
    let space = offer
        .on_space
        .then(|| filled(Levels { space: true }, "Notifications in this space"));
    room.into_iter().chain(space).collect()
}

/// The messages written in a space itself.
fn space_messages(offer: &Offer) -> Vec<Filled> {
    let open = |space| navigator::OpenMessages { space };
    let selected = offer
        .space_selected
        .then(|| filled(open(false), "Open the messages in the selected space"));
    let shown = offer
        .on_space
        .then(|| filled(open(true), "Open the messages in this space"));
    selected.into_iter().chain(shown).collect()
}

fn set_level(offer: &Offer) -> Vec<Filled> {
    if !offer.mutable {
        return Vec::new();
    }
    // Whether another app set a level for the room is the account's to say, so
    // only the dialog offers to follow it.
    [
        (LevelArg::Default, "Notify in this room: the default"),
        (LevelArg::All, "Notify in this room: all messages"),
        (
            LevelArg::Mentions,
            "Notify in this room: mentions and keywords",
        ),
        (
            LevelArg::Quiet,
            "Notify in this room: mentions and keywords, no unread dot",
        ),
        (LevelArg::Mute, "Notify in this room: nothing"),
    ]
    .into_iter()
    .map(|(level, title)| {
        let set = SetLevel {
            level,
            space: false,
        };
        filled(set, title)
    })
    .collect()
}

fn room_mentions(offer: &Offer) -> Vec<Filled> {
    let title = if offer.everyone_counts {
        "Don't count @room as a mention in this room"
    } else {
        "Count @room as a mention in this room"
    };
    offer
        .mutable
        .then(|| filled(SetRoomMentions::default(), title))
        .into_iter()
        .collect()
}

fn themes(offer: &Offer) -> Vec<Filled> {
    let themes = offer.themes.iter().cloned();
    themes
        .map(|(theme, name)| {
            filled(
                appearance::SelectTheme { theme },
                format!("Use the theme {name}"),
            )
        })
        .collect()
}

fn theme_modes(_: &Offer) -> Vec<Filled> {
    use appearance::{Mode, SetMode};
    [
        (Mode::Dark, "Use the dark theme"),
        (Mode::Light, "Use the light theme"),
        (Mode::System, "Use the system's light or dark theme"),
    ]
    .into_iter()
    .map(|(mode, title)| filled(SetMode { mode }, title))
    .collect()
}

fn split_from_inbox(_: &Offer) -> Vec<Filled> {
    use crate::notify::actions::{SplitArg, SplitSelected};
    [
        (SplitArg::Right, "Open the selected room to the right"),
        (SplitArg::Down, "Open the selected room below"),
    ]
    .into_iter()
    .map(|(direction, title)| filled(SplitSelected { direction }, title))
    .collect()
}

fn inbox_tabs(_: &Offer) -> Vec<Filled> {
    use crate::notify::actions::{SetTab, TabArg};
    [
        (TabArg::Messages, "Show the unread messages in the inbox"),
        (TabArg::Invites, "Show the invitations in the inbox"),
        (TabArg::Requests, "Show who asks to join, in the inbox"),
        (TabArg::Removals, "Show removals and deletions in the inbox"),
    ]
    .into_iter()
    .map(|(tab, title)| filled(SetTab { tab }, title))
    .collect()
}

fn inbox_filters(_: &Offer) -> Vec<Filled> {
    use crate::notify::actions::{FilterArg, SetFilter};
    [
        (FilterArg::All, "List every message in the inbox"),
        (FilterArg::Mentions, "List only mentions in the inbox"),
        (FilterArg::Direct, "List only direct messages in the inbox"),
        (FilterArg::Threads, "List only thread replies in the inbox"),
    ]
    .into_iter()
    .map(|(filter, title)| filled(SetFilter { filter }, title))
    .collect()
}

fn fix_findings(_: &Offer) -> Vec<Filled> {
    use crate::workspace::privacy_actions::{Fix, WayArg};
    [
        (None, "Fix the selected finding"),
        (Some(WayArg::Rooms), "Reset the selected finding's rooms"),
        (
            Some(WayArg::Setting),
            "Open the setting of the selected finding",
        ),
    ]
    .into_iter()
    .map(|(way, title)| filled(Fix { finding: None, way }, title))
    .collect()
}

fn theme_tabs(_: &Offer) -> Vec<Filled> {
    use crate::workspace::theme_editor_actions::{ShowTab, TabArg};
    [
        (TabArg::Colours, "Show the theme's colours"),
        (TabArg::Shape, "Show the theme's shape"),
        (TabArg::Text, "Show the theme's fonts"),
        (TabArg::Icons, "Show the theme's icons"),
    ]
    .into_iter()
    .map(|(tab, title)| filled(ShowTab { tab }, title))
    .collect()
}

fn network_map_accounts(offer: &Offer) -> Vec<Filled> {
    use crate::workspace::network_map_actions::SetAccountFilter;
    if offer.accounts.len() < 2 {
        return Vec::new();
    }
    let all = filled(
        SetAccountFilter { account: None },
        "Show every account in the network map",
    );
    let each = offer.accounts.iter().map(|(account, name)| {
        let account = Some(*account);
        naming(
            SetAccountFilter { account },
            "Show only the network map of",
            name,
        )
    });
    std::iter::once(all).chain(each).collect()
}

fn network_map_numbers(_: &Offer) -> Vec<Filled> {
    use crate::workspace::network_map_actions::{EditNumber, NumberArg};
    [
        (
            NumberArg::Connections,
            "Type how many connections the network map's filter goes",
        ),
        (
            NumberArg::PeoplePerRoom,
            "Type how many people each room shows in the network map",
        ),
        (
            NumberArg::PeopleTotal,
            "Type how many people the network map shows",
        ),
        (
            NumberArg::CenterForce,
            "Type the network map's center force",
        ),
        (NumberArg::RepelForce, "Type the network map's repel force"),
        (NumberArg::LinkForce, "Type the network map's link force"),
        (
            NumberArg::LinkDistance,
            "Type the network map's link distance",
        ),
        (
            NumberArg::NodeSpacing,
            "Type the network map's node spacing",
        ),
    ]
    .into_iter()
    .map(|(number, title)| {
        let number = Some(number);
        filled(EditNumber { number }, title)
    })
    .collect()
}

fn network_map_pans(_: &Offer) -> Vec<Filled> {
    use crate::workspace::network_map_actions::{DirectionArg, Pan};
    [
        (DirectionArg::Left, "Move the network map's view left"),
        (DirectionArg::Right, "Move the network map's view right"),
        (DirectionArg::Up, "Move the network map's view up"),
        (DirectionArg::Down, "Move the network map's view down"),
    ]
    .into_iter()
    .map(|(direction, title)| filled(Pan { direction }, title))
    .collect()
}

fn network_map_size_modes(_: &Offer) -> Vec<Filled> {
    use crate::workspace::network_map_actions::{SetSizeMode, SizeModeArg};
    [
        (
            SizeModeArg::Dual,
            "Size rooms by memberships and activity (dual)",
        ),
        (SizeModeArg::Members, "Size rooms by memberships only"),
        (SizeModeArg::Activity, "Size rooms by message activity only"),
    ]
    .into_iter()
    .map(|(mode, title)| filled(SetSizeMode { mode }, title))
    .collect()
}

fn network_map_directs(_: &Offer) -> Vec<Filled> {
    use crate::workspace::network_map_actions::{DirectsArg, SetDirects};
    [
        (
            DirectsArg::Lines,
            "Show direct chats as lines between people",
        ),
        (DirectsArg::Rooms, "Show direct chats as rooms"),
        (
            DirectsArg::Hidden,
            "Leave direct chats out of the network map",
        ),
    ]
    .into_iter()
    .map(|(directs, title)| filled(SetDirects { directs }, title))
    .collect()
}

fn network_map_windows(_: &Offer) -> Vec<Filled> {
    use crate::workspace::network_map_actions::{SetWindow, WindowArg};
    [
        (WindowArg::Hours24, "Measure room activity over 24 hours"),
        (WindowArg::Days7, "Measure room activity over 7 days"),
        (WindowArg::Days30, "Measure room activity over 30 days"),
        (
            WindowArg::All,
            "Measure room activity over all local history",
        ),
    ]
    .into_iter()
    .map(|(window, title)| filled(SetWindow { window }, title))
    .collect()
}

fn network_map_labels(_: &Offer) -> Vec<Filled> {
    use crate::workspace::network_map_actions::{LabelsArg, SetLabels};
    [
        (LabelsArg::Auto, "Show network map labels automatically"),
        (LabelsArg::All, "Show all network map labels"),
        (LabelsArg::None, "Hide network map labels"),
    ]
    .into_iter()
    .map(|(labels, title)| filled(SetLabels { labels }, title))
    .collect()
}

fn finding_filters(_: &Offer) -> Vec<Filled> {
    use crate::workspace::privacy_actions::{SetFilter, SeverityArg};
    [
        (SeverityArg::All, "List findings of every severity"),
        (SeverityArg::High, "List only findings of high severity"),
        (SeverityArg::Medium, "List only findings of medium severity"),
        (SeverityArg::Info, "List only findings worth knowing"),
    ]
    .into_iter()
    .map(|(severity, title)| filled(SetFilter { severity }, title))
    .collect()
}

fn finding_accounts(offer: &Offer) -> Vec<Filled> {
    use crate::workspace::privacy_actions::ShowAccount;
    if offer.accounts.len() < 2 {
        return Vec::new();
    }
    let all = filled(
        ShowAccount { account: None },
        "List the findings of every account",
    );
    let each = offer.accounts.iter().map(|(account, name)| {
        let account = Some(*account);
        naming(ShowAccount { account }, "List only the findings of", name)
    });
    std::iter::once(all).chain(each).collect()
}

fn switch_profiles(offer: &Offer) -> Vec<Filled> {
    let others = offer.profiles.iter();
    others
        .map(|(name, title)| {
            let name = name.clone();
            filled(
                actions::profile::Switch {
                    name,
                    ..Default::default()
                },
                format!("Switch to the profile {title}"),
            )
        })
        .collect()
}

/// The contrast that is not in use, and the system's.
fn contrasts(offer: &Offer) -> Vec<Filled> {
    use appearance::{Contrast, SetContrast};
    let (contrast, title) = if offer.tokens.high_contrast {
        (Contrast::Normal, "Use the theme of normal contrast")
    } else {
        (Contrast::High, "Use the high-contrast theme")
    };
    let contrast_of = |contrast, title| filled(SetContrast { contrast }, title);
    vec![
        contrast_of(contrast, title),
        contrast_of(Contrast::System, "Use the system's contrast"),
    ]
}

fn browse_accounts(offer: &Offer) -> Vec<Filled> {
    let places = offer.accounts.iter().zip(1..);
    let others = places.filter(|((account, _), _)| *account != offer.browsed);
    others
        .map(|((_, name), place)| {
            naming(
                navigator::BrowseNthAccount { place },
                "Browse the rooms of",
                name,
            )
        })
        .collect()
}

/// One entry, `title`, where the account is plain, else `verb` with its name
/// for each account.
fn for_accounts<A: Action>(
    offer: &Offer,
    title: &str,
    verb: &str,
    action: impl Fn(Option<usize>) -> A,
) -> Vec<Filled> {
    if offer.account_known || offer.accounts.len() == 1 {
        return vec![filled(action(None), title)];
    }
    let accounts = offer.accounts.iter();
    accounts
        .map(|(account, name)| naming(action(Some(*account)), verb, name))
        .collect()
}

fn verify(offer: &Offer) -> Vec<Filled> {
    use crate::workspace::verification_actions::Open;
    for_accounts(
        offer,
        "Verify devices or set up recovery",
        "Verify devices or set up recovery of",
        |account| Open { account },
    )
}

/// For each account that uses Tor, by its name.
fn circuits(offer: &Offer) -> Vec<Filled> {
    use crate::workspace::account_actions::TorCircuit;
    let accounts = offer.accounts.iter();
    accounts
        .filter(|(account, _)| offer.over_tor.contains(account))
        .map(|(account, name)| {
            let account = Some(*account);
            naming(TorCircuit { account }, "Show the Tor circuit of", name)
        })
        .collect()
}

/// For each account that uses Tor, by its name: which of them reconnects is
/// to be plain.
fn new_circuits(offer: &Offer) -> Vec<Filled> {
    use crate::workspace::account_actions::NewTorCircuit;
    let accounts = offer.accounts.iter();
    accounts
        .filter(|(account, _)| offer.over_tor.contains(account))
        .map(|(account, name)| {
            let account = Some(*account);
            naming(NewTorCircuit { account }, "New Tor circuit for", name)
        })
        .collect()
}

/// For each account that has a VPN exit, by its name.
fn new_exits(offer: &Offer) -> Vec<Filled> {
    use crate::workspace::account_actions::NewExit;
    let accounts = offer.accounts.iter();
    accounts
        .filter(|(account, _)| offer.with_exit.contains(account))
        .map(|(account, name)| {
            let account = Some(*account);
            naming(NewExit { account }, "New VPN exit for", name)
        })
        .collect()
}

/// For each account that is not paused, by its name: which of them goes
/// quiet is to be plain.
fn pauses(offer: &Offer) -> Vec<Filled> {
    use crate::workspace::account_actions::Pause;
    let accounts = offer.accounts.iter();
    accounts
        .filter(|(account, _)| offer.pausable.contains(account))
        .map(|(account, name)| {
            let account = Some(*account);
            naming(Pause { account }, "Pause", name)
        })
        .collect()
}

/// For each account that rests, by its name.
fn resumes(offer: &Offer) -> Vec<Filled> {
    use crate::workspace::account_actions::Resume;
    let accounts = offer.accounts.iter();
    accounts
        .filter(|(account, _)| offer.resting.contains(account))
        .map(|(account, name)| {
            let account = Some(*account);
            naming(Resume { account }, "Connect the paused account", name)
        })
        .collect()
}

fn connections(offer: &Offer) -> Vec<Filled> {
    use crate::workspace::account_actions::Connection;
    for_accounts(
        offer,
        "Change the account's connection (Tor, proxy, direct)",
        "Change the connection (Tor, proxy, direct) of",
        |account| Connection { account },
    )
}

fn devices(offer: &Offer) -> Vec<Filled> {
    use crate::workspace::account_actions::Devices;
    for_accounts(
        offer,
        "Manage the account's devices",
        "Manage the devices of",
        |account| Devices {
            account,
            device: None,
        },
    )
}

fn removals(offer: &Offer) -> Vec<Filled> {
    use crate::workspace::account_actions::Remove;
    for_accounts(
        offer,
        "Sign out the account and remove it from Kyubi",
        "Remove from Kyubi and sign out",
        |account| Remove { account },
    )
}

/// One entry where the account is plain, else one for each account.
fn account_settings(offer: &Offer) -> Vec<Filled> {
    use crate::workspace::account_settings_actions::OpenSettings;
    if offer.account_known || offer.accounts.len() == 1 {
        return vec![filled(
            OpenSettings::default(),
            "Open this account's settings",
        )];
    }
    let accounts = offer.accounts.iter();
    accounts
        .map(|(account, name)| {
            let account = Some(*account);
            naming(OpenSettings { account }, "Open the settings of", name)
        })
        .collect()
}

fn show_spaces(offer: &Offer) -> Vec<Filled> {
    let spaces = offer.spaces.iter();
    spaces
        .map(|(space, name)| {
            let space = *space;
            filled(
                navigator::ShowNthSpace { space },
                format!("Show the space {name}"),
            )
            .by_place()
        })
        .collect()
}

/// `title` for `action`, where it does something.
fn when(does: bool, action: impl Action, title: &str) -> Vec<Filled> {
    does.then(|| filled(action, title)).into_iter().collect()
}

fn space_up(offer: &Offer) -> Vec<Filled> {
    let title = "Move this space up on the space rail";
    when(offer.space_steps[0], navigator::MoveSpaceUp, title)
}

fn space_down(offer: &Offer) -> Vec<Filled> {
    let title = "Move this space down on the space rail";
    when(offer.space_steps[1], navigator::MoveSpaceDown, title)
}

fn space_on(offer: &Offer) -> Vec<Filled> {
    let title = "Pin the selected space to the space rail";
    when(offer.pinnable, navigator::PinSpace::default(), title)
}

fn space_off(offer: &Offer) -> Vec<Filled> {
    let title = "Unpin this space from the space rail";
    when(offer.on_space, navigator::UnpinSpace::default(), title)
}

fn account_left(offer: &Offer) -> Vec<Filled> {
    let title = "Move this account to the left on the account rail";
    when(offer.account_steps[0], navigator::MoveAccountLeft, title)
}

fn account_right(offer: &Offer) -> Vec<Filled> {
    let title = "Move this account to the right on the account rail";
    when(offer.account_steps[1], navigator::MoveAccountRight, title)
}

fn account_rail(offer: &Offer) -> Vec<Filled> {
    use kyubi_settings::groups::AccountRail;
    let style = offer.listed.iter();
    style
        .map(|style| match style.account_rail {
            AccountRail::Top => "Put the account rail at the bottom",
            AccountRail::Bottom => "Put the account rail at the top",
        })
        .map(|title| filled(navigator::ToggleAccountRail, title))
        .collect()
}

fn show_outside(offer: &Offer) -> Vec<Filled> {
    offer
        .outside
        .then(|| filled(navigator::ShowOutside, "Show the rooms outside any space"))
        .into_iter()
        .collect()
}

fn show_direct(offer: &Offer) -> Vec<Filled> {
    offer
        .direct
        .then(|| filled(navigator::ShowDirect, "Show the direct messages"))
        .into_iter()
        .collect()
}

/// The orders the navigator's rooms are not in.
fn room_orders(offer: &Offer) -> Vec<Filled> {
    let Some(now) = offer.listed.as_ref().map(|listed| listed.sort) else {
        return Vec::new();
    };
    [
        (RoomSort::Recent, "Sort the rooms by latest activity"),
        (RoomSort::Name, "Sort the rooms by name"),
        (RoomSort::SpaceOrder, "Sort the rooms as their space does"),
    ]
    .into_iter()
    .filter(|(sort, _)| *sort != now)
    .map(|(sort, title)| filled(navigator::SetSort { sort }, title))
    .collect()
}

/// The rows the navigator does not draw.
fn room_rows(offer: &Offer) -> Vec<Filled> {
    let Some(now) = offer.listed.as_ref().map(|listed| listed.rows) else {
        return Vec::new();
    };
    [
        (
            RoomRows::Preview,
            "Show each room's latest message in the navigator",
        ),
        (
            RoomRows::Compact,
            "Show rooms by name alone in the navigator",
        ),
    ]
    .into_iter()
    .filter(|(rows, _)| *rows != now)
    .map(|(rows, title)| filled(navigator::SetRows { rows }, title))
    .collect()
}

/// Whether the navigator shows the open room by itself, the other way.
fn follow_open(offer: &Offer) -> Vec<Filled> {
    let title = match offer.listed.as_ref().map(|listed| listed.follow_open_room) {
        Some(true) => "Stop always showing the open room in the navigator",
        Some(false) => "Always show the open room in the navigator",
        None => return Vec::new(),
    };
    vec![filled(navigator::ToggleFollow, title)]
}

fn reveal_room(offer: &Offer) -> Vec<Filled> {
    offer
        .room
        .then(|| filled(navigator::RevealFocused, "Show this room in the navigator"))
        .into_iter()
        .collect()
}

fn quick_reactions(offer: &Offer) -> Vec<Filled> {
    let quick = offer.quick_reactions.iter();
    quick
        .map(|(nth, name)| {
            let title = format!("React to the selected message with {name}");
            filled(accounts::QuickReact { nth: *nth }, title)
        })
        .collect()
}

fn toggle_reactions(offer: &Offer) -> Vec<Filled> {
    (1..)
        .zip(&offer.reactions)
        .map(|(nth, key)| {
            // A picture no pack names has no name to tell it by.
            let title = if key == NO_NAME {
                format!("Add or take back reaction {nth}")
            } else {
                format!("Add or take back the reaction {key}")
            };
            filled(accounts::ToggleNthReaction { nth }, title).by_place()
        })
        .collect()
}

/// The buttons under the selected message.
fn press_buttons(offer: &Offer) -> Vec<Filled> {
    let buttons = offer.buttons.iter();
    buttons
        .map(|(press, name)| naming(press.clone(), "Press the button", name))
        .collect()
}

/// What opens or resets the settings of the room in view, and of the space
/// the navigator shows.
fn own_settings<A: Action>(
    offer: &Offer,
    action: fn(bool) -> A,
    titles: [&'static str; 2],
) -> Vec<Filled> {
    [false, true]
        .into_iter()
        .zip(offer.own_settings)
        .zip(titles)
        .filter(|((_, there), _)| *there)
        .map(|((space, _), title)| filled(action(space), title))
        .collect()
}

fn open_own_settings(offer: &Offer) -> Vec<Filled> {
    use crate::workspace::room_settings_actions::OpenSettings;
    let titles = [
        "Open this room's settings",
        "Open the settings of the space shown",
    ];
    own_settings(offer, |space| OpenSettings { space }, titles)
}

fn reset_own_settings(offer: &Offer) -> Vec<Filled> {
    use crate::workspace::room_settings_actions::ResetSettings;
    let titles = [
        "Reset this room's settings",
        "Reset the settings of the space shown",
    ];
    own_settings(offer, |space| ResetSettings { space }, titles)
}

fn retry_invite(offer: &Offer) -> Vec<Filled> {
    use crate::workspace::invite_actions::RetryWithHistory;
    offer
        .failed_invite
        .then(|| {
            let title = "Retry the failed invite, sharing the room's history";
            filled(RetryWithHistory::default(), title)
        })
        .into_iter()
        .collect()
}

fn invite_without_history(offer: &Offer) -> Vec<Filled> {
    use crate::workspace::invite_actions::SendWithoutHistory;
    offer
        .failed_invite
        .then(|| {
            let title = "Send the failed invite without the room's history";
            filled(SendWithoutHistory::default(), title)
        })
        .into_iter()
        .collect()
}

fn log_levels(_: &Offer) -> Vec<Filled> {
    use crate::workspace::log_actions::{LevelArg, SetLevel};
    [
        (LevelArg::Error, "Show errors only"),
        (LevelArg::Warn, "Show warnings and errors"),
        (LevelArg::Info, "Show info and above"),
        (LevelArg::Debug, "Show debug and above"),
        (LevelArg::Trace, "Show every level"),
    ]
    .into_iter()
    .map(|(level, title)| filled(SetLevel { level }, title))
    .collect()
}

fn log_columns(_: &Offer) -> Vec<Filled> {
    use crate::workspace::log_actions::{ColumnArg, SortBy};
    [
        (ColumnArg::Time, "Sort the log by time"),
        (ColumnArg::Level, "Sort the log by level"),
        (ColumnArg::Account, "Sort the log by account"),
        (ColumnArg::Event, "Sort the log by event"),
        (ColumnArg::Source, "Sort the log by source"),
        (ColumnArg::Details, "Sort the log by details"),
    ]
    .into_iter()
    .map(|(column, title)| filled(SortBy { column }, title))
    .collect()
}

fn go_to_tabs(offer: &Offer) -> Vec<Filled> {
    let tabs = offer.tabs.iter();
    tabs.map(|(tab, title)| {
        let tab = *tab;
        naming(actions::ActivateTab { tab }, "Go to the tab", title)
    })
    .collect()
}

/// Offered once there are two groups to tell apart.
fn go_to_groups(offer: &Offer) -> Vec<Filled> {
    if offer.groups < 2 {
        return Vec::new();
    }
    (1..=offer.groups)
        .map(|group| {
            filled(
                actions::FocusGroup { group },
                format!("Go to group {group}"),
            )
            .by_place()
        })
        .collect()
}

/// The directions, in the order of `Offer::moves`.
const TOWARDS: [(Towards, &str); 4] = [
    (Towards::Left, "left"),
    (Towards::Down, "down"),
    (Towards::Up, "up"),
    (Towards::Right, "right"),
];

fn move_panel(offer: &Offer) -> Vec<Filled> {
    let ways = TOWARDS.into_iter().zip(offer.moves).filter(|(_, can)| *can);
    ways.map(|((direction, word), _)| {
        let title = format!("Move this tab {word}");
        filled(actions::MovePanel { direction }, title)
    })
    .collect()
}

fn move_group(offer: &Offer) -> Vec<Filled> {
    let ways = TOWARDS.into_iter().zip(offer.group_moves);
    ways.filter(|(_, can)| *can)
        .map(|((direction, word), _)| {
            let title = format!("Move this group {word}");
            filled(actions::MoveGroup { direction }, title)
        })
        .collect()
}

/// A region, in words. Nothing moves to the left dock, which is the
/// navigator's (D94).
fn region_words(region: RegionArg) -> &'static str {
    match region {
        RegionArg::Left => dock_words(Side::Left),
        RegionArg::Right => dock_words(Side::Right),
        RegionArg::Bottom => dock_words(Side::Bottom),
        RegionArg::Centre => "the centre",
    }
}

fn move_to_region(offer: &Offer) -> Vec<Filled> {
    let regions = offer.regions.iter().copied();
    regions
        .map(|region| {
            let title = format!("Move this tab to {}", region_words(region));
            filled(actions::MoveToRegion { region }, title)
        })
        .collect()
}

fn move_group_to_region(offer: &Offer) -> Vec<Filled> {
    let regions = offer.group_regions.iter().copied();
    regions
        .map(|region| {
            let title = format!("Move this group to {}", region_words(region));
            filled(actions::MoveGroupToRegion { region }, title)
        })
        .collect()
}

fn open_layouts(offer: &Offer) -> Vec<Filled> {
    let open = |name: &str, title: String| {
        let name = Some(name.to_owned());
        filled(actions::OpenLayout { name, place: None }, title)
    };
    let presets = Preset::ALL.into_iter().map(Preset::name);
    let list = filled(
        actions::OpenLayout::default(),
        "List the layouts, to rename or delete one",
    );
    let previous = offer
        .replaced
        .then(|| open("previous", "Go back to the previous layout".to_owned()));
    let saved = offer.layouts.iter();
    presets
        .map(|name| open(name, format!("Use the {name} layout")))
        .chain([list])
        .chain(previous)
        .chain(saved.map(|name| open(name, format!("Open the layout {name}"))))
        .collect()
}

fn save_layout(_: &Offer) -> Vec<Filled> {
    vec![filled(actions::SaveLayout::default(), "Save this layout")]
}
