// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Every behaviour is a named action (D25): these are the workspace's, bound
//! in [`crate::keymap`], listed by the palette and dispatched by
//! `kyubi-ctl do`. Each one carries out one `kyubi-core::layout` edit.

#![expect(
    clippy::unsafe_derive_deserialize,
    reason = "the unsafe is in the impls gpui's Action derive generates; these argument structs hold plain enums, integers and strings"
)]

use gpui::{Action, actions};
use schemars::JsonSchema;
use serde::Deserialize;

actions!(
    tab_group,
    [
        /// Focus the group to the left; at the region's edge, the dock on that side.
        FocusLeft,
        /// Focus the group below; at the region's edge, the dock on that side.
        FocusDown,
        /// Focus the group above; at the region's edge, the dock on that side.
        FocusUp,
        /// Focus the group to the right; at the region's edge, the dock on that side.
        FocusRight,
        /// Focus the next group of the region in reading order.
        FocusNext,
        /// Focus the previous group of the region in reading order.
        FocusPrev,
        /// Focus the most recent dock, or from a dock the centre.
        ToggleDockFocus,
        /// Focus the region's previous group (its most recent other group).
        FocusPreviousGroup,
        /// Split right; the new group shows a new-tab panel.
        SplitRight,
        /// Split below; the new group shows a new-tab panel.
        SplitDown,
        /// Move the active panel out into a new group to the right.
        SplitOutRight,
        /// Move the active panel out into a new group below.
        SplitOutDown,
        /// Merge this group's panels into the region's previous group.
        Merge,
        /// Swap with the next group of the region in reading order.
        SwapNext,
        /// Flip the parent split between side by side and stacked.
        FlipAxis,
        /// Rotate the groups of the parent split forward.
        RotateForward,
        /// Rotate the groups of the parent split back.
        RotateBack,
        /// Close the active panel.
        Close,
        /// Close the group, every tab in it.
        CloseGroup,
        /// Close every tab of the group but the active one.
        CloseOtherTabs,
        /// Close every other group of the region.
        CloseOthers,
        /// Toggle zoom on the focused group.
        ToggleZoom,
        /// Collapse the group to a strip.
        Collapse,
        /// Expand a collapsed group.
        Restore,
        /// Equalize every split of the region.
        Equalize,
        /// Make the focused group narrower.
        Narrower,
        /// Make the focused group wider.
        Wider,
        /// Make the focused group shorter.
        Shorter,
        /// Make the focused group taller.
        Taller,
        /// Activate the last tab, however many there are.
        LastTab,
        /// Activate the next tab.
        NextTab,
        /// Activate the previous tab.
        PrevTab,
        /// List the tabs of the group, to go to one of them.
        ListTabs,
    ]
);

actions!(
    workspace,
    [
        /// Open the navigator, or focus it if it is open.
        OpenNavigator,
        /// Open the account manager, or focus it if it is open.
        OpenAccountManager,
        /// Open settings, or focus them if they are open.
        OpenSettings,
        /// Open the log viewer, or focus it if it is open.
        OpenLog,
        /// Show the log viewer, or hide its dock while it is on screen there.
        ToggleLog,
        /// Open a new tab: a list of the rooms and views, filtered as typed, whose choice opens in its place.
        NewTab,
        /// Replace the workspace with the `classic` layout, keeping the room being read.
        ResetLayout,
        /// Open the panel closed last again, where it was.
        ReopenClosed,
        /// Discard unread room settings: an account whose own room settings cannot be read starts again without them.
        DiscardUnreadRoomSettings,
        /// Discard unread account settings: an account whose own settings cannot be read starts again without them.
        DiscardUnreadAccountSettings,
        /// Go back to the panel that had focus before this one.
        JumpBack,
        /// Go forward again after going back.
        JumpForward,
    ]
);

/// Replace the workspace with a layout: one the profile saved, one that comes
/// with kyubi, or `previous`, the one the last layout opened replaced; with no
/// name, list them.
#[derive(Clone, Default, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = workspace)]
pub struct OpenLayout {
    /// The layout's name, such as `classic` or `two chats`; none lists the
    /// layouts.
    #[serde(default)]
    pub name: Option<String>,
    /// Which of the profile's layouts it is, counted from 0, where several
    /// have the name. It counts only while the layout there has that name.
    #[serde(default)]
    pub place: Option<usize>,
}

/// Save the workspace as a layout of the profile (D480); with no name, ask
/// for one.
#[derive(Clone, Default, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = workspace)]
pub struct SaveLayout {
    /// What to call it.
    #[serde(default)]
    pub name: Option<String>,
    /// Whether it keeps the rooms open in it, rather than the arrangement
    /// alone; it does when this is not given.
    #[serde(default)]
    pub rooms: Option<bool>,
    /// Whether to replace the layout that has the name without asking.
    #[serde(default)]
    pub replace: bool,
    /// Which layout to replace, as for [`OpenLayout`].
    #[serde(default)]
    pub place: Option<usize>,
}

/// Rename a layout the profile saved; with no new name, ask for one.
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = workspace)]
pub struct RenameLayout {
    /// The layout's name.
    pub name: String,
    /// What to call it from now on.
    #[serde(default)]
    pub to: Option<String>,
    /// Which layout it is, as for [`OpenLayout`].
    #[serde(default)]
    pub place: Option<usize>,
}

/// Delete a layout the profile saved, without asking.
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = workspace)]
pub struct DeleteLayout {
    /// The layout's name.
    pub name: String,
    /// Which layout it is, as for [`OpenLayout`].
    #[serde(default)]
    pub place: Option<usize>,
}

/// The actions of the list of layouts (D480), on the layout selected in it.
pub mod layouts {
    gpui::actions!(
        layouts,
        [
            /// Ask for a name to save the workspace under.
            SaveNew,
            /// Ask whether to save the workspace over the layout selected.
            SaveOverSelected,
            /// Rename the layout selected.
            RenameSelected,
            /// Ask whether to delete the layout selected.
            DeleteSelected,
            /// Keep the rooms in the layout being saved, or the arrangement alone.
            ToggleRooms,
        ]
    );
}

/// The appearance's actions.
pub mod appearance {
    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// A theme mode, as an action argument.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum Mode {
        /// The operating system's.
        System,
        /// Light.
        Light,
        /// Dark.
        Dark,
    }

    /// Use the light theme, the dark one or the operating system's, by
    /// saving `appearance.colours.mode` in the settings file of the window's profile.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = appearance)]
    pub struct SetMode {
        /// Which theme.
        pub mode: Mode,
    }

    /// A theme's contrast, as an action argument.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum Contrast {
        /// The ordinary themes.
        Normal,
        /// The high-contrast themes.
        High,
        /// What the operating system asks for.
        System,
    }

    /// Use the high-contrast themes, the ordinary ones, or those the
    /// operating system asks for, light or dark as
    /// before, by saving `appearance.colours.contrast` in the settings file of the
    /// window's profile.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = appearance)]
    pub struct SetContrast {
        /// Which contrast.
        pub contrast: Contrast,
    }

    /// Use a theme, one that comes with Kyubi or one of your own, by saving
    /// `appearance.colours.theme` in the settings file of the window's profile.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = appearance)]
    pub struct SelectTheme {
        /// The name of the theme's folder.
        pub theme: String,
    }

    gpui::actions!(
        appearance,
        [
            /// Use Kyubi's own theme, and take no colours from another.
            UseKyubiTheme,
            /// Remove the colours of your own from the settings of the window's profile.
            RemoveOwnColours,
            /// Open the folder your own themes are in, and make it if there is none.
            OpenThemesFolder,
            /// Read your own themes again.
            ReloadThemes,
            /// Use the fonts that the theme brings, now and whenever a theme has the same files.
            UseThemeFonts,
            /// Draw in Kyubi's own fonts in place of those that the theme brings.
            KeepOwnFonts,
        ]
    );
}

/// The answers to the question about a link from outside Kyubi (D711).
pub mod link_question {
    gpui::actions!(
        link_question,
        [
            /// Go to the question about a link that came from outside Kyubi.
            GoTo,
            /// Choose the next answer to it.
            Next,
            /// Choose the answer before.
            Prev,
            /// Give the chosen answer.
            Confirm,
            /// Open nothing.
            Dismiss,
            /// Scroll a long link down.
            ScrollDown,
            /// Scroll a long link up.
            ScrollUp,
        ]
    );
}

/// The profiles' actions (D240): which one the window shows, and which are
/// connected.
pub mod profile {
    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    gpui::actions!(
        profile,
        [
            /// Open the profile switcher: every profile, to show, connect or disconnect one.
            OpenSwitcher,
            /// Bring Kyubi to the front with the list of profiles, as the entry in the menu of
            /// the taskbar's icon does.
            Choose,
            /// Show the next connected profile.
            Next,
            /// Show the previous connected profile.
            Previous,
            /// Disconnect the profile selected in the switcher.
            UnloadSelected,
            /// Rename the profile selected in the switcher.
            RenameSelected,
            /// Ask what becomes of the accounts of the profile selected in the switcher, then delete it.
            DeleteSelected,
            /// Delete the profile although accounts to be signed out may lose their encrypted history.
            ConfirmKeyLoss,
            /// Connect the profile selected in the switcher, which waits, now.
            ConnectSelectedNow,
        ]
    );

    /// Show a profile, connecting its accounts if it is not connected. Where
    /// one that never runs together with it is connected, ask first.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = profile)]
    pub struct Switch {
        /// The profile's name, as its settings directory has it.
        pub name: String,
        /// The names of the profiles that may be disconnected for it, where
        /// they never run together with it; it then connects after a random
        /// wait.
        #[serde(default)]
        pub disconnect: Vec<String>,
    }

    /// Connect a profile that waits for its time without the rest of its
    /// wait. It never connects one while another that is kept apart from it
    /// runs.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = profile)]
    pub struct ConnectNow {
        /// The profile's name; none for the one that waits.
        #[serde(default)]
        pub name: Option<String>,
        /// Whether what this gives away was read; without it, Kyubi says so
        /// and asks.
        #[serde(default)]
        pub agreed: bool,
    }

    /// Disconnect a profile: its accounts stop and its stores close. While
    /// one of them is still sending, the first asks and the second does it.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = profile)]
    pub struct Unload {
        /// The profile's name; none for the one shown.
        #[serde(default)]
        pub name: Option<String>,
    }

    /// Make a new profile and show it; with no label, ask for one.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = profile)]
    pub struct Create {
        /// What to call it.
        #[serde(default)]
        pub label: Option<String>,
    }

    /// Move an account to another profile: it stops, and connects there. With
    /// neither `to` nor `new`, ask for the profile.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = profile)]
    pub struct MoveAccount {
        /// The account's number, from 1; none for the one selected in the
        /// account manager, or else the one browsed.
        #[serde(default)]
        pub account: Option<usize>,
        /// The name of the profile it goes to.
        #[serde(default)]
        pub to: Option<String>,
        /// What to call the profile made for it, instead of `to`.
        #[serde(default)]
        pub new: Option<String>,
    }

    /// Delete a profile, once it is chosen for each of its accounts whether
    /// it moves to another profile or is signed out and removed: this asks.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = profile)]
    pub struct Delete {
        /// The profile's name; none for the one shown.
        #[serde(default)]
        pub name: Option<String>,
    }

    /// Rename a profile, its settings folder included; one that is connected
    /// disconnects for it and connects again. With no label, ask for one.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = profile)]
    pub struct Rename {
        /// The profile's name; none for the one shown.
        #[serde(default)]
        pub name: Option<String>,
        /// What to call it from now on.
        #[serde(default)]
        pub label: Option<String>,
    }
}

/// The palette's own actions. A module of their own, because `palette::Close`
/// and `tab_group::Close` would otherwise be two structs named `Close`.
pub mod palette {
    gpui::actions!(
        palette,
        [
            /// Open the command palette.
            Open,
            /// Close the palette and restore the previous focus.
            Close,
            /// Select the next entry.
            SelectNext,
            /// Select the previous entry.
            SelectPrev,
            /// Put the keyboard in the filter of a new tab, from its list.
            FocusFilter,
            /// Run the selected action.
            Confirm,
        ]
    );
}

/// The quick switcher's actions (D370). Moving in it, going to the selected
/// place and closing it are the palette's.
pub mod switcher {
    gpui::actions!(
        switcher,
        [
            /// Go to a room, a space, a panel or a view by name, on any
            /// account.
            Open,
            /// Open the selected room in a tab that is kept.
            OpenTab,
            /// Open the selected room in a new group to the right.
            OpenRight,
            /// Open the selected room in a new group below.
            OpenBelow,
        ]
    );
}

actions!(
    app,
    [
        /// Quit kyubi.
        Quit,
        /// Lock kyubi until the passphrase is entered: it ends and starts
        /// again.
        Lock,
        /// Do what `escape` does where the keyboard is. On a key that copies
        /// too, what is there to copy is copied first.
        Escape,
        /// Zoom in: draw everything in the window one step larger.
        ZoomIn,
        /// Zoom out: draw everything in the window one step smaller.
        ZoomOut,
        /// Reset the zoom to 100 %.
        ResetZoom,
        /// Give the window the whole screen, or take it back.
        ToggleFullScreen,
    ]
);

/// A direction on the screen, as an action argument.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Towards {
    /// To the left.
    Left,
    /// Down.
    Down,
    /// Up.
    Up,
    /// To the right.
    Right,
}

/// Move the active panel one step towards a side of the screen: into the
/// group that lies there, else into a new group at that edge of its own.
/// The keyboard's form of dragging a tab (D100).
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = tab_group)]
pub struct MovePanel {
    /// Which way.
    pub direction: Towards,
}

/// Move the whole group past the one that lies towards a side of the
/// screen, with all its tabs. The keyboard's form of dragging a group
/// (D102).
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = tab_group)]
pub struct MoveGroup {
    /// Which way.
    pub direction: Towards,
}

/// Focus a group of the centre by its place in reading order.
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = workspace)]
pub struct FocusGroup {
    /// The group's place, from 1.
    pub group: usize,
}

/// The actions on one panel: keeping a preview (D99), pinning a tab (D963),
/// closing a panel by its number (D160) and dropping a dragged panel, room
/// (D100) or group (D102).
pub mod panel {
    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Keep a preview: it stays when the next preview opens. What a double
    /// click on its tab does.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = panel)]
    pub struct KeepOpen {
        /// The panel's number, as in its `kyubi.panel.<view>.<p>` ID. The
        /// focused panel when absent, or the navigator's preview while the
        /// navigator has focus.
        #[serde(default)]
        pub panel: Option<u64>,
    }

    /// Pin a tab, or unpin it (D963): it stands first in its group, shows
    /// its icon only, and stays when others close.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = panel)]
    pub struct TogglePin {
        /// The panel's number, as in `KeepOpen`. The focused panel when
        /// absent.
        #[serde(default)]
        pub panel: Option<u64>,
    }

    /// Close a panel by its number, wherever it is, a dock's too (D160).
    /// What a middle click on its tab, its X and its context menu do;
    /// `tab_group::Close` closes the centre's focused one.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = panel)]
    pub struct Close {
        /// The panel's number, as in its `kyubi.panel.<view>.<p>` ID.
        pub panel: u64,
    }

    /// What was dragged.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum What {
        /// An open panel, by its number.
        Panel(u64),
        /// A room of the navigator, by its interned (account, room) key,
        /// as in its `.entry.<k>` ID.
        Entry(u64),
        /// A whole tab group, by the number of any panel in it.
        Group(u64),
    }

    /// Where in a group it was dropped.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum Place {
        /// Into the group, as its last tab.
        Centre,
        /// Into a new group above.
        Top,
        /// Into a new group below.
        Bottom,
        /// Into a new group to the left.
        Left,
        /// Into a new group to the right.
        Right,
        /// Into the group's tabs, before the tab at this place from 0.
        Tab(usize),
    }

    /// Drop a panel, a room of the navigator or a whole group onto a
    /// group. What letting go of a drag does; `tab_group::MovePanel`,
    /// `tab_group::MoveGroup` and the navigator's open actions are its
    /// keyboard forms.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = panel)]
    pub struct Drop {
        /// What is dropped.
        pub what: What,
        /// The group, by the number of any panel in it.
        pub onto: u64,
        /// Where in the group.
        pub place: Place,
    }
}

/// A dock, as an action argument.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// The left dock.
    Left,
    /// The right dock.
    Right,
    /// The bottom dock.
    Bottom,
}

/// A region, as an action argument.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RegionArg {
    /// The centre.
    Centre,
    /// The left dock.
    Left,
    /// The right dock.
    Right,
    /// The bottom dock.
    Bottom,
}

/// Bring a panel forward: focus its group and make it the active tab. What
/// selecting a tab through the accessibility tree does.
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = tab_group)]
pub struct ActivatePanel {
    /// The panel's number, as in its `kyubi.panel.<view>.<p>` ID.
    pub panel: u64,
}

/// Bring forward the focused group's tab at place `tab`, from 1, by the
/// core's `activate`, which refuses a place the group does not have (D104,
/// D105).
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = tab_group)]
pub struct ActivateTab {
    /// The tab's place in the group, from 1.
    pub tab: usize,
}

/// Move one divider of a split: `delta` weight from the child after it to
/// child `child` (a negative `delta` moves it the other way), by the core's
/// `resize`, which keeps both children at the minimum weight. What a
/// divider's accessibility Increment, Decrement and `SetValue` do; the
/// relative `ctrl-w <` and `>` resize the focused group's nearest split.
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = tab_group)]
pub struct ResizeSplit {
    /// The split, `index.generation` as the snapshot and the divider's
    /// `kyubi.split.<i>.<g>.divider.<c>` ID name it.
    pub split: String,
    /// The child before the divider, counted from 0.
    pub child: usize,
    /// Basis points of the split (100 is one percent).
    pub delta: i64,
}

/// Focus a dock, showing it if hidden.
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = workspace)]
pub struct FocusDock {
    /// Which dock.
    pub side: Side,
}

/// Show or hide a dock.
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = workspace)]
pub struct ToggleDock {
    /// Which dock.
    pub side: Side,
}

/// Turn auto-hide on or off for a dock.
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = workspace)]
pub struct ToggleDockAutoHide {
    /// Which dock.
    pub side: Side,
}

/// Make a dock larger (positive) or smaller (negative), in em or lines.
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = workspace)]
pub struct ResizeDock {
    /// Which dock.
    pub side: Side,
    /// The change in em (side docks) or lines (the bottom dock).
    pub delta: i64,
}

/// Move the focused panel to a region.
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = workspace)]
pub struct MoveToRegion {
    /// Where to.
    pub region: RegionArg,
}

/// Move the whole focused group to a region.
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = workspace)]
pub struct MoveGroupToRegion {
    /// Where to.
    pub region: RegionArg,
}
