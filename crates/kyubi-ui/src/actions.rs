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
        /// Split right; the new group shows a copy of the active panel.
        SplitRight,
        /// Split below; the new group shows a copy of the active panel.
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
        /// Activate the next tab.
        NextTab,
        /// Activate the previous tab.
        PrevTab,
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
        /// Replace the workspace with the `classic` layout, keeping the room being read.
        ResetLayout,
    ]
);

/// Replace the workspace with a layout preset, keeping the room being read;
/// with no name, list the layouts in the palette.
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = workspace)]
pub struct OpenLayout {
    /// The layout's name, such as `classic` or `two chats`; none lists the
    /// layouts.
    #[serde(default)]
    pub name: Option<String>,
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
            /// Run the selected action.
            Confirm,
        ]
    );
}

actions!(
    app,
    [
        /// Quit kyubi.
        Quit,
    ]
);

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
