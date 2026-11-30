// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The dev-only automation protocol (D25): line-delimited JSON over a
//! per-user local socket, shared by `kyubi-automation` (the app side) and
//! `kyubi-ctl` (the shell side). Each line is one [`Request`] or one
//! [`Response`]; the first request on a connection is [`Request::Hello`]
//! with the token from the discovery file
//! ([testing-and-automation.md](../../docs/testing-and-automation.md#transport-discovery-and-the-token)).
//!
//! No message carries a Matrix identifier: panels are named by their
//! `PanelId` and their view kind, never by an account or room.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

/// The protocol version. The server rejects a client that is newer.
pub const PROTOCOL_VERSION: u32 = 1;

/// The name of the discovery file's directory inside the isolated data root.
pub const DISCOVERY_DIR: &str = "automation";

/// The release-check sentinel: an automation build's `hello` carries it in its
/// build ID, so the string is reachable from code that always runs when the
/// endpoint is compiled in, and the release job fails if a binary contains it.
pub const SENTINEL: &str = "kyubi-automation-endpoint-sentinel-v1";

/// What the app writes to `<data root>/automation/<pid>.json`, owner-only.
#[derive(Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Discovery {
    /// The app's process ID.
    pub pid: u32,
    /// When the app started, in Unix milliseconds.
    pub started_at: u64,
    /// The endpoint: a named pipe path on Windows, a socket path elsewhere.
    pub endpoint: String,
    /// The connection token, 64 hex digits.
    pub token: String,
    /// [`PROTOCOL_VERSION`] of the app.
    pub protocol_version: u32,
    /// The build ID, which carries the release-check sentinel.
    pub build_id: String,
}

/// One request from `kyubi-ctl`.
#[derive(Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    /// The first message: the token and the client's protocol version.
    Hello {
        /// The token from the discovery file.
        token: String,
        /// The client's [`PROTOCOL_VERSION`].
        protocol_version: u32,
    },
    /// List every registered action with its documentation.
    Actions,
    /// Dispatch one action by name, with optional JSON arguments, to the
    /// focused element.
    Do {
        /// `namespace::Name`.
        action: String,
        /// The action's arguments, or null.
        #[serde(default)]
        args: serde_json::Value,
    },
    /// Send keystrokes through the real keymap, space-separated as GPUI
    /// writes them (`ctrl-w v`).
    Keys {
        /// The keystrokes.
        keys: String,
    },
    /// The semantic snapshot: regions, groups, panels and focus.
    Snapshot,
    /// Render the window to a PNG file at `path`.
    Screenshot {
        /// An absolute path the app writes the PNG to.
        path: String,
    },
    /// Close the window and exit.
    Shutdown,
}

/// One response from the app.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Response {
    /// The answer to `hello`.
    Hello {
        /// The app's [`PROTOCOL_VERSION`].
        protocol_version: u32,
        /// The app's build ID.
        build_id: String,
    },
    /// The answer to `actions`.
    Actions {
        /// Every action, sorted by name.
        actions: Vec<ActionInfo>,
    },
    /// The request succeeded and has no other payload.
    Done,
    /// The answer to `do` and `keys`: the input was dispatched and the next
    /// frame drawn.
    Dispatched {
        /// Whether the workspace changed (its edit revision moved).
        revision_changed: bool,
    },
    /// The answer to `snapshot`.
    Snapshot(Box<Snapshot>),
    /// The request failed.
    Error {
        /// A stable machine-readable code.
        code: ErrorCode,
        /// A message that names the step, never the data.
        message: String,
    },
}

/// Why a request failed.
#[derive(Serialize, Deserialize, schemars::JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The first message was not a valid `hello`, or its token was wrong.
    Unauthorized,
    /// The client is newer than the app.
    ProtocolMismatch,
    /// The line was not a valid request.
    BadRequest,
    /// No action has that name, or its arguments did not parse.
    UnknownAction,
    /// The layout refused the edit the action asked for.
    Refused,
    /// The app could not do what was asked (for example, render the frame).
    Failed,
}

/// One registered action.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct ActionInfo {
    /// `namespace::Name`.
    pub name: String,
    /// The first line of its documentation, if it has any.
    pub doc: Option<String>,
}

/// The semantic snapshot of a window: what the core's layout says, plus
/// each panel's view kind and label.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct Snapshot {
    /// Light or dark, as the app resolved it.
    pub appearance: String,
    /// The centre, then the left, right and bottom docks.
    pub regions: Vec<RegionSnapshot>,
    /// The focused tab group's ID, as `index.generation`.
    pub focus_group: String,
    /// The focused panel's ID.
    pub focus_panel: u64,
    /// The zoomed tab group, if any.
    pub zoomed: Option<String>,
}

/// One region of the workspace.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct RegionSnapshot {
    /// `centre`, `left`, `right` or `bottom`.
    pub region: String,
    /// `shown`, `hidden` or `auto_hide`; always `shown` for the centre.
    pub visibility: String,
    /// The dock's size in text units, or 0 for the centre.
    pub size: u32,
    /// The region's tree, or none for an empty dock.
    pub tree: Option<NodeSnapshot>,
}

/// One node of a layout tree.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NodeSnapshot {
    /// A split with its children and their weights.
    Split {
        /// The node's ID, as `index.generation`.
        id: String,
        /// `horizontal` (side by side) or `vertical` (stacked).
        axis: String,
        /// Weights in basis points, summing to 10 000.
        weights: Vec<u32>,
        /// The children, in order.
        children: Vec<NodeSnapshot>,
    },
    /// A tab group with its panels.
    TabGroup {
        /// The node's ID, as `index.generation`.
        id: String,
        /// The panels, in tab order.
        panels: Vec<PanelSnapshot>,
        /// The index of the active panel.
        active: usize,
        /// Whether the group is collapsed to a strip.
        collapsed: bool,
    },
}

/// One panel.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct PanelSnapshot {
    /// The panel's `PanelId`.
    pub id: u64,
    /// The view kind, such as `start`, `room_list` or `log`.
    pub view: String,
    /// The panel's accessible label.
    pub label: String,
}
