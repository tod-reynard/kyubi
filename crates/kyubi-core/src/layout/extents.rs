// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! How the docks are drawn in a window of a given size (LT-23). The shell
//! turns the window's pixel size into whole text units; which docks yield
//! is decided here, by the rule `draw_state` reads too.
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::read::*;
#[cfg(verus_only)]
use super::*;
use super::{CENTRE_MIN_EM, CENTRE_MIN_LINES, Layout, Region, Visibility};
use vstd::prelude::*;

verus! {

/// How one dock is drawn in a window (LT-23).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DockExtent {
    /// The size the dock is drawn at, in em for a side dock and in lines
    /// for the bottom dock; zero when it is not drawn.
    pub size: u32,
    /// Whether the dock is drawn over the edge of the centre, taking no
    /// space from it: an auto-hide dock, or a shown dock that yields
    /// because the window is too small.
    pub overlay: bool,
}

/// How the three docks are drawn in a window (LT-23).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DockExtents {
    /// The left dock.
    pub left: DockExtent,
    /// The right dock.
    pub right: DockExtent,
    /// The bottom dock.
    pub bottom: DockExtent,
}

/// LT-23: how dock `d` is drawn in a window of `win_em` by `win_lines`
/// text units. While a group is zoomed no dock is drawn: zoom hides the
/// docks until unzoom (D17), and the zoomed group fills the window
/// wherever it is, a dock's group included, so it is not drawn in its
/// dock's band (corrected 2026-12-19, L2-6 of the audit of 2026-12-16).
/// Without a zoom, a hidden dock is not drawn. A shown dock is drawn beside
/// the centre at its stored size, unless it yields. An auto-hide dock, and
/// a shown dock that yields, is drawn exactly when the model's focus is in
/// it, as an overlay.
pub open spec fn dock_extent(m: LayoutModel, d: Region, win_em: nat, win_lines: nat) -> DockExtent {
    let over = m.dock_visibility[d] is AutoHide || yields(m, d, win_em, win_lines);
    let unzoomed = m.zoomed is None;
    let drawn = unzoomed && m.dock_visibility[d] !is Hidden && (!over || m.nodes[m.focus].region
        == d);
    DockExtent {
        size: if drawn {
            m.dock_size[d] as u32
        } else {
            0
        },
        overlay: drawn && over,
    }
}

/// The space dock `d` takes from the centre: its size when it is drawn
/// beside the centre, and nothing when it is hidden or an overlay.
pub open spec fn dock_takes(m: LayoutModel, d: Region, win_em: nat, win_lines: nat) -> nat {
    let e = dock_extent(m, d, win_em, win_lines);
    if e.overlay {
        0
    } else {
        e.size as nat
    }
}

impl Layout {
    /// How dock `d` is drawn.
    fn dock_extent_of(&self, d: Region, win_em: u32, win_lines: u32) -> (r: DockExtent)
        requires
            d !is Centre,
        ensures
            r == dock_extent(self@.now, d, win_em as nat, win_lines as nat),
    {
        proof {
            use_type_invariant(self);
        }
        let vis = self.arena.dock_visibility(d);
        let size = self.arena.dock_size(d);
        let held = self.arena.region(self.arena.focus()).same(d);
        let unzoomed = self.arena.zoomed().is_none();
        let left: u64 = match self.arena.dock_visibility(Region::Left) {
            Visibility::Shown => u64::from(self.arena.dock_size(Region::Left)),
            _ => 0,
        };
        let right: u64 = match self.arena.dock_visibility(Region::Right) {
            Visibility::Shown => u64::from(self.arena.dock_size(Region::Right)),
            _ => 0,
        };
        let bottom: u64 = match self.arena.dock_visibility(Region::Bottom) {
            Visibility::Shown => u64::from(self.arena.dock_size(Region::Bottom)),
            _ => 0,
        };
        let too_small = match d {
            Region::Right => u64::from(win_em) < left + right + u64::from(CENTRE_MIN_EM),
            Region::Left => u64::from(win_em) < left + u64::from(CENTRE_MIN_EM),
            _ => u64::from(win_lines) < bottom + u64::from(CENTRE_MIN_LINES),
        };
        let yielded = matches!(vis, Visibility::Shown) && too_small;
        let over = matches!(vis, Visibility::AutoHide) || yielded;
        let drawn = unzoomed && !matches!(vis, Visibility::Hidden) && (!over || held);
        DockExtent {
            size: if drawn {
                size
            } else {
                0
            },
            overlay: drawn && over,
        }
    }

    /// Each dock's drawn size and whether it is drawn as an overlay, in a
    /// window of `window_em` by `window_lines` whole text units (LT-23). No
    /// stored size or visibility changes. A shown dock yields, and is then
    /// drawn as an overlay, only when the centre would otherwise get less
    /// than its minimum; an auto-hide or yielded dock is drawn exactly
    /// when the model's focus is in it. While a group is zoomed no dock is
    /// drawn, the dock that holds the zoomed group included: the shell
    /// draws the zoomed group alone, filling the window.
    pub fn dock_extents(&self, window_em: u32, window_lines: u32) -> (r: DockExtents)
        ensures
            r.left == dock_extent(self@.now, Region::Left, window_em as nat, window_lines as nat),
            r.right == dock_extent(self@.now, Region::Right, window_em as nat, window_lines as nat),
            r.bottom == dock_extent(
                self@.now,
                Region::Bottom,
                window_em as nat,
                window_lines as nat,
            ),
            // LT-23 again, in literal terms: a zoom draws no dock.
            self@.now.zoomed is Some ==> r.left == (DockExtent { size: 0, overlay: false })
                && r.right == (DockExtent { size: 0, overlay: false }) && r.bottom == (DockExtent {
                size: 0,
                overlay: false,
            }),
    {
        DockExtents {
            left: self.dock_extent_of(Region::Left, window_em, window_lines),
            right: self.dock_extent_of(Region::Right, window_em, window_lines),
            bottom: self.dock_extent_of(Region::Bottom, window_em, window_lines),
        }
    }
}

} // verus!
