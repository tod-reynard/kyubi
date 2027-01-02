// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Named actions for the 2D profile network map (`network_map::*`, D25, D1070).
//!
//! Every pointer click, drag or toolbar toggle maps onto one of these actions
//! so mouse, keyboard, command palette and `kyubi-ctl do` share one surface.

#![expect(
    clippy::unsafe_derive_deserialize,
    reason = "the unsafe is in the impls gpui's Action derive generates; these argument structs hold plain data"
)]

use gpui::Action;
use kyubi_core::map_view::Directs;
use kyubi_core::network_map::{ActivityWindow, LabelMode, NodeKind, NodeRef, SizeMode};
use schemars::JsonSchema;
use serde::Deserialize;

/// Entity kind argument for [`SelectNode`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NodeKindArg {
    /// An own account of the active profile.
    Account,
    /// A Matrix space.
    Space,
    /// A Matrix room.
    Room,
    /// A locally observed person.
    Person,
}

impl NodeKindArg {
    /// Converts into `kyubi_core::network_map::NodeKind`.
    #[must_use]
    pub const fn into_core(self) -> NodeKind {
        match self {
            Self::Account => NodeKind::Account,
            Self::Space => NodeKind::Space,
            Self::Room => NodeKind::Room,
            Self::Person => NodeKind::Person,
        }
    }

    /// Converts from `kyubi_core::network_map::NodeKind`.
    #[must_use]
    pub const fn from_core(kind: NodeKind) -> Self {
        match kind {
            NodeKind::Account => Self::Account,
            NodeKind::Space => Self::Space,
            NodeKind::Room => Self::Room,
            NodeKind::Person => Self::Person,
        }
    }
}

/// Room sizing mode argument for [`SetSizeMode`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SizeModeArg {
    /// Outer square = memberships; inner core & halo = msgs/day.
    Dual,
    /// Outer square = memberships only.
    Members,
    /// Outer square and core = msgs/day only.
    Activity,
}

impl SizeModeArg {
    /// Converts into `kyubi_core::network_map::SizeMode`.
    #[must_use]
    pub const fn into_core(self) -> SizeMode {
        match self {
            Self::Dual => SizeMode::Dual,
            Self::Members => SizeMode::Members,
            Self::Activity => SizeMode::Activity,
        }
    }
}

/// Activity window argument for [`SetWindow`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WindowArg {
    /// Last 24 hours.
    #[serde(rename = "24h")]
    Hours24,
    /// Last 7 days.
    #[serde(rename = "7d")]
    Days7,
    /// Last 30 days.
    #[serde(rename = "30d")]
    Days30,
    /// All locally indexed history.
    All,
}

impl WindowArg {
    /// Converts into `kyubi_core::network_map::ActivityWindow`.
    #[must_use]
    pub const fn into_core(self) -> ActivityWindow {
        match self {
            Self::Hours24 => ActivityWindow::Hours24,
            Self::Days7 => ActivityWindow::Days7,
            Self::Days30 => ActivityWindow::Days30,
            Self::All => ActivityWindow::All,
        }
    }
}

/// Label visibility mode argument for [`SetLabels`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LabelsArg {
    /// Prominent and zoomed-in labels with collision avoidance.
    Auto,
    /// All labels with collision avoidance.
    All,
    /// Hide canvas labels (selection/hover still appear in the inspector).
    None,
}

impl LabelsArg {
    /// Converts into `kyubi_core::network_map::LabelMode`.
    #[must_use]
    pub const fn into_core(self) -> LabelMode {
        match self {
            Self::Auto => LabelMode::Auto,
            Self::All => LabelMode::All,
            Self::None => LabelMode::None,
        }
    }
}

/// Select a specific node by `(kind, id)` (opaque profile-interned handle).
#[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = network_map)]
pub struct SelectNode {
    /// Node entity kind.
    pub kind: NodeKindArg,
    /// Opaque profile-interned handle.
    pub id: u64,
}

/// A node of the map.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
pub struct NodeArg {
    /// Node entity kind.
    pub kind: NodeKindArg,
    /// Opaque profile-interned handle.
    pub id: u64,
}

impl NodeArg {
    /// The node it names.
    #[must_use]
    pub const fn into_core(self) -> NodeRef {
        NodeRef {
            kind: self.kind.into_core(),
            id: self.id,
        }
    }

    /// Names `node`.
    #[must_use]
    pub const fn from_core(node: NodeRef) -> Self {
        Self {
            kind: NodeKindArg::from_core(node.kind),
            id: node.id,
        }
    }
}

/// Show only a node with what it is connected to, beside others shown this
/// way, or stop that.
#[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = network_map)]
pub struct FilterNode {
    /// Which node; the selected one when absent.
    #[serde(default)]
    pub node: Option<NodeArg>,
}

/// Leave a node out of the map.
#[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = network_map)]
pub struct HideNode {
    /// Which node; the selected one when absent.
    #[serde(default)]
    pub node: Option<NodeArg>,
}

/// How direct chats are shown, for [`SetDirects`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DirectsArg {
    /// As lines between the people in them.
    Lines,
    /// As rooms.
    Rooms,
    /// Not at all.
    Hidden,
}

impl DirectsArg {
    /// Converts into `kyubi_core::map_view::Directs`.
    #[must_use]
    pub const fn into_core(self) -> Directs {
        match self {
            Self::Lines => Directs::Lines,
            Self::Rooms => Directs::Rooms,
            Self::Hidden => Directs::Hidden,
        }
    }
}

/// Show direct chats as lines between people, as rooms, or not at all.
#[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = network_map)]
pub struct SetDirects {
    /// `lines`, `rooms`, or `hidden`.
    pub directs: DirectsArg,
}

/// Open the selected room explicitly through one active-profile account (1-based).
#[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = network_map)]
pub struct OpenSelectedAs {
    /// Account position in the active profile, starting from 1.
    pub account: usize,
}

/// Filter the network map to one active-profile account (1-based), or all accounts when absent.
#[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = network_map)]
pub struct SetAccountFilter {
    /// Account position starting from 1; `None` shows the whole active profile.
    #[serde(default)]
    pub account: Option<usize>,
}

/// Switch how rooms encode membership size and message activity.
#[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = network_map)]
pub struct SetSizeMode {
    /// `dual`, `members`, or `activity`.
    pub mode: SizeModeArg,
}

/// Change the local activity measurement window (`24h`, `7d`, `30d`, `all`).
#[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = network_map)]
pub struct SetWindow {
    /// Window length.
    pub window: WindowArg,
}

/// A number in the controls of the map.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NumberArg {
    /// How many connections from a chosen node the filter goes.
    Connections,
    /// The most people shown for each room.
    PeoplePerRoom,
    /// The most people shown on the whole map.
    PeopleTotal,
    /// The pull towards the middle, in percent of the usual.
    CenterForce,
    /// How strongly nodes push each other away, in percent of the usual.
    RepelForce,
    /// How strongly lines pull their ends together, in percent of the usual.
    LinkForce,
    /// How long lines like to be, in percent of the usual.
    LinkDistance,
    /// The free space kept around a node, in pixels at a zoom of 100%.
    NodeSpacing,
}

/// Give a number of the controls a value. One beyond the number's range
/// becomes the end it is beyond.
#[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = network_map)]
pub struct SetNumber {
    /// Which number.
    pub number: NumberArg,
    /// Its new value.
    pub to: u32,
}

/// Move a number of the controls by steps, which are larger for a larger
/// number.
#[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = network_map)]
pub struct StepNumber {
    /// Which number; the one the keys are on when absent.
    #[serde(default)]
    pub number: Option<NumberArg>,
    /// How many steps, fewer than 0 for down.
    pub by: i32,
}

/// Type a number of the controls.
#[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = network_map)]
pub struct EditNumber {
    /// Which number; the one the keys are on when absent.
    #[serde(default)]
    pub number: Option<NumberArg>,
}

/// Put the keys on a number of the controls.
#[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = network_map)]
pub struct SelectNumber {
    /// Which number.
    pub number: NumberArg,
}

/// Select a node that the search of the map found, and bring it into the middle.
#[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = network_map)]
pub struct TakeFound {
    /// Its place in the list, from 1; the one the keys are on when absent.
    #[serde(default)]
    pub place: Option<usize>,
}

/// A direction on the screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DirectionArg {
    /// To the left.
    Left,
    /// To the right.
    Right,
    /// Up.
    Up,
    /// Down.
    Down,
}

/// Select the nearest node that lies this way from the selected one, or from the
/// middle of the view.
#[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = network_map)]
pub struct StepTowards {
    /// Which way.
    pub direction: DirectionArg,
}

/// Move the view over the map, as a scroll bar does: to the right shows what
/// is further right.
#[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = network_map)]
pub struct Pan {
    /// Which way.
    pub direction: DirectionArg,
}

/// Show a room or a space in the map: the one the navigator has selected, or
/// the room of the focused panel.
#[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = network_map)]
pub struct ShowRoom {
    /// This space instead, by its number of the navigator's account, as in its
    /// `.tab.<k>` ID.
    #[serde(default)]
    pub space: Option<u64>,
}

/// Set canvas label mode (`auto`, `all`, or `none`).
#[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = network_map)]
pub struct SetLabels {
    /// Label visibility mode.
    pub labels: LabelsArg,
}

gpui::actions!(
    network_map,
    [
        /// Open or focus the active profile's 2D network map.
        Open,
        /// Open or close the active profile's 2D network map.
        Toggle,
        /// Show the person of the focused panel, or the one selected in it, in
        /// the map.
        ShowPerson,
        /// Find a room, a space or a person in the map by its name.
        FindNode,
        /// Go to the next node that was found.
        FoundNext,
        /// Go to the node before that was found.
        FoundPrev,
        /// Close the search of the map.
        LeaveFind,
        /// Select the next node in canonical order.
        StepNext,
        /// Select the previous node in canonical order.
        StepPrev,
        /// Jump selection to the next space hub.
        StepSpaceNext,
        /// Jump selection to the previous space hub.
        StepSpacePrev,
        /// Open the selected room (asking which account when 2+ share it).
        OpenSelected,
        /// Pin or unpin the selected node in place.
        TogglePin,
        /// Show or hide directed space hierarchy arcs.
        ToggleHierarchy,
        /// Show or hide the outline of each space around what is in it.
        ToggleHulls,
        /// Draw every node as a circle, or each type in its own shape.
        ToggleCircles,
        /// Colour nodes by their type, or each in its own colour.
        ToggleTypeColours,
        /// Show or hide the pictures of people, rooms and spaces.
        TogglePictures,
        /// Count the members of a space's rooms in its size, or not.
        ToggleSpaceRooms,
        /// Show or hide locally observed people nodes.
        TogglePeople,
        /// Draw replies and mentions as lines between people, or not.
        ToggleTalk,
        /// Turn direct chats from lines into rooms, and then off.
        NextDirects,
        /// Show the hidden nodes again.
        ShowHidden,
        /// Show everything again: nothing chosen and nothing hidden.
        ClearFilter,
        /// Cycle canvas labels between auto, all, and none.
        CycleLabels,
        /// Cycle room sizing between dual, members, and activity.
        NextSizeMode,
        /// Pause or resume live message signal animations along edges.
        ToggleSignals,
        /// Emit a sample burst of message signals along visible edges.
        BurstSignals,
        /// Zoom the network map canvas in.
        ZoomIn,
        /// Zoom the network map canvas out.
        ZoomOut,
        /// Fit all visible nodes inside the canvas viewport.
        Fit,
        /// Re-run the force layout from deterministic initial coordinates.
        Reseed,
        /// Unpin every node, re-seed positions, and fit the graph to view.
        ResetLayout,
        /// Give the forces their usual values again.
        ResetForces,
        /// Give the people limits the values of the settings again.
        ResetLimits,
        /// Give the number the keys are on its usual value again.
        ResetNumber,
        /// Put the keys on the next number of the controls, opening them.
        NextNumber,
        /// Put the keys on the number before, opening the controls.
        PrevNumber,
        /// Take the keys off the numbers.
        LeaveNumbers,
        /// Take the number that is typed.
        ApplyNumber,
        /// Leave the number as it was.
        CancelNumber,
        /// Show or hide the Display & Forces popover panel.
        ToggleControls,
        /// Show or hide the right-hand node inspector panel.
        ToggleInspector,
        /// Show or hide the visual encoding legend overlay.
        ToggleLegend,
        /// Clear the current node selection and close any chooser.
        ClearSelection,
        /// Cancel the multi-account room-open chooser.
        CancelChooseAccount,
        /// Fetch full member lists (`GET /rooms/{roomId}/members`) for lazy-loaded
        /// rooms in the active profile so cross-room people links populate (D1071).
        SyncMembers,
        /// Cancel an in-progress network-map member-list fetch (D1071).
        CancelSyncMembers,
    ]
);
