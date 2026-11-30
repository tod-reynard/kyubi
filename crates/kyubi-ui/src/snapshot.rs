// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The semantic snapshot of a workspace (D25): the regions, layout trees,
//! panels and focus, read from the core's layout. No field carries a Matrix
//! identifier; panels are named by `PanelId` and view kind.

/// A window's workspace.
#[derive(Debug)]
pub struct WorkspaceSnap {
    /// `light` or `dark`.
    pub appearance: &'static str,
    /// Centre, left, right, bottom.
    pub regions: Vec<RegionSnap>,
    /// The focused group, `index.generation`.
    pub focus_group: String,
    /// The focused panel's `PanelId`.
    pub focus_panel: u64,
    /// The zoomed group, if any.
    pub zoomed: Option<String>,
    /// How many edits have succeeded.
    pub revision: u64,
}

/// One region.
#[derive(Debug)]
pub struct RegionSnap {
    /// `centre`, `left`, `right` or `bottom`.
    pub region: &'static str,
    /// `shown`, `hidden` or `auto_hide`.
    pub visibility: &'static str,
    /// Size in text units; 0 for the centre.
    pub size: u32,
    /// The tree, or none for an empty dock.
    pub tree: Option<NodeSnap>,
}

/// One node of a layout tree.
#[derive(Debug)]
pub enum NodeSnap {
    /// A split.
    Split {
        /// `index.generation`.
        id: String,
        /// `horizontal` or `vertical`.
        axis: &'static str,
        /// Basis points.
        weights: Vec<u32>,
        /// The children.
        children: Vec<NodeSnap>,
    },
    /// A tab group.
    TabGroup {
        /// `index.generation`.
        id: String,
        /// The panels in tab order.
        panels: Vec<PanelSnap>,
        /// The active tab's index.
        active: usize,
        /// Whether it is collapsed.
        collapsed: bool,
    },
}

/// One panel.
#[derive(Debug)]
pub struct PanelSnap {
    /// Its `PanelId`.
    pub id: u64,
    /// Its view kind.
    pub view: &'static str,
    /// Its accessible label.
    pub label: &'static str,
}
