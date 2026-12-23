// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! How the docks are drawn in a window of a given size (LT-23). The shell
//! turns the window's pixel size into whole text units; which docks yield
//! is decided here, by the rule `draw_state` reads too. And what a press on
//! a dock's button does, which goes by what is drawn (LT-59, D491).
#[cfg(verus_only)]
use super::geometry::*;
#[cfg(verus_only)]
use super::keyboard::*;
#[cfg(verus_only)]
use super::local::*;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::pick::*;
#[cfg(verus_only)]
use super::read::*;
#[cfg(verus_only)]
use super::util::*;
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

/// What a press on dock `d`'s button does (LT-59, D491), for the shell to
/// carry out on the same workspace with an edit it has already. A press is
/// the button in the window bar, the dock's key and its menu's first entry
/// alike.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DockPress {
    /// Nothing: `d` is the centre, or a dock with no panel.
    Refuse,
    /// Hide the dock, with `toggle_dock`. It stands beside the centre, or
    /// would without the zoom that has a group of it fill the window.
    Hide,
    /// Hand the focus back to the centre, with `toggle_dock_focus`, which
    /// ends a zoom. The dock is an auto-hide dock or one that yields, drawn
    /// over the centre or with a group of it filling the window by a zoom,
    /// and it keeps its stored visibility.
    Leave,
    /// Show the dock, with `toggle_dock`. It is hidden and there is room
    /// for it beside the centre, so the focus stays where it is.
    Show,
    /// Focus the dock, with `focus_dock`, which shows a hidden dock and ends
    /// a zoom. The dock is not drawn, and showing it alone would not draw
    /// it.
    Focus,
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

/// LT-59: dock `d` is on screen in a window of `win_em` by `win_lines` text
/// units: it has a panel, and it is drawn beside the centre or over it, or
/// a group of it fills the window by a zoom. `dock_extent` gives a size to
/// a shown dock with no panel too, which has nothing to draw (D491).
pub closed spec fn spec_dock_drawn(m: LayoutModel, d: Region, win_em: nat, win_lines: nat) -> bool {
    &&& d !is Centre
    &&& m.roots.contains_key(d)
    &&& (dock_extent(m, d, win_em, win_lines).size > 0 || (m.zoomed matches Some(z) && m.region_of(
        z,
    ) == d))
}

/// LT-59: what a press on dock `d`'s button does. A dock that is on screen
/// goes away: an auto-hide dock and one that yields by giving up the focus,
/// which keeps their stored visibility, and any other by being hidden, all
/// of them under a zoom as without one. One that is not on screen is drawn:
/// a hidden dock is shown where that alone draws it beside the centre, which
/// no zoom and room for it allow, and any other gets the focus.
pub closed spec fn spec_dock_press(
    m: LayoutModel,
    d: Region,
    win_em: nat,
    win_lines: nat,
) -> DockPress {
    let shown = LayoutModel {
        dock_visibility: m.dock_visibility.insert(d, Visibility::Shown),
        ..m
    };
    if d is Centre || !m.roots.contains_key(d) {
        DockPress::Refuse
    } else if spec_dock_drawn(m, d, win_em, win_lines) {
        if m.dock_visibility[d] is AutoHide || yields(m, d, win_em, win_lines) {
            DockPress::Leave
        } else {
            DockPress::Hide
        }
    } else if m.dock_visibility[d] is Hidden && m.zoomed is None && !yields(
        shown,
        d,
        win_em,
        win_lines,
    ) {
        DockPress::Show
    } else {
        DockPress::Focus
    }
}

/// The group focus goes to in region `r` (LT-21) is a tab group of `r`.
proof fn lemma_region_target_is_in_its_region(m: LayoutModel, r: Region, q: NodeId)
    requires
        region_target(m, r, q),
    ensures
        m.is_group(q),
        m.region_of(q) == r,
{
    let pred = pick_pred(m.nodes, Some(r), None, false);
    lemma_first_such(m.mru, pred);
    if first_such(m.mru, pred) is None {
        let s = choose|s: Seq<NodeId>| #[trigger]
            is_reading_order(m, r, s) && s.len() > 0 && s[0] == q;
        assert(s.contains(s[0]));
    }
}

/// LT-59, D491's sentences: a dock's button always shows or hides the dock.
/// Let `m2` be the workspace after the edit that the answer names, by that
/// edit's own contract, and `unzoomed` the workspace as it was but for its
/// zoom. In the same window the dock is then on screen exactly when it was
/// not before, and no zoom is left. A dock that was on screen and is drawn
/// over the centre in `unzoomed` keeps its stored visibility, as every dock
/// does, and the focus is back in the centre. Any other that was on screen
/// is hidden. So no press ends a dock's auto-hide, and one that yields stays
/// shown and comes back beside the centre once the window has grown. A dock
/// that comes in where a group was zoomed has the focus, and one that comes
/// in beside the centre without a zoom to end leaves the focus where it was.
/// What is stored of the other docks stays, and so does every size.
pub proof fn lemma_lt59_a_press_shows_or_hides_the_dock(
    m: LayoutModel,
    m2: LayoutModel,
    d: Region,
    win_em: nat,
    win_lines: nat,
)
    requires
        m.wf(),
        match spec_dock_press(m, d, win_em, win_lines) {
            DockPress::Refuse => false,
            DockPress::Hide | DockPress::Show => visibility_set(
                m,
                m2,
                d,
                toggled(m.dock_visibility[d]),
            ),
            DockPress::Leave => toggle_target(m, m2.focus) && focused_post(m, m2, m2.focus),
            DockPress::Focus => region_target(m, d, m2.focus) && focused_post(m, m2, m2.focus),
        },
    ensures
        spec_dock_drawn(m2, d, win_em, win_lines) <==> !spec_dock_drawn(m, d, win_em, win_lines),
        m2.zoomed is None,
        ({
            let unzoomed = LayoutModel { zoomed: None, ..m };
            let over = dock_extent(unzoomed, d, win_em, win_lines).overlay;
            spec_dock_drawn(m, d, win_em, win_lines) ==> if over {
                m2.dock_visibility == m.dock_visibility && m2.region_of(m2.focus) is Centre
            } else {
                m2.dock_visibility[d] is Hidden
            }
        }),
        m.dock_visibility[d] is AutoHide ==> m2.dock_visibility[d] is AutoHide,
        yields(m, d, win_em, win_lines) ==> m2.dock_visibility[d] is Shown,
        !spec_dock_drawn(m, d, win_em, win_lines) && m.zoomed is Some ==> m2.region_of(m2.focus)
            == d,
        !spec_dock_drawn(m, d, win_em, win_lines) && m.zoomed is None && !dock_extent(
            m2,
            d,
            win_em,
            win_lines,
        ).overlay ==> m2.focus == m.focus,
        forall|e: Region| e != d ==> #[trigger] m2.dock_visibility[e] == m.dock_visibility[e],
        m2.dock_size == m.dock_size,
{
    if region_target(m, d, m2.focus) {
        lemma_region_target_is_in_its_region(m, d, m2.focus);
    }
    if region_target(m, Region::Centre, m2.focus) {
        lemma_region_target_is_in_its_region(m, Region::Centre, m2.focus);
    }
}

impl Layout {
    /// Whether dock `d`, if it is shown, yields: its size and the centre's
    /// least size do not fit in the window, for the right dock with the left
    /// one's size while that is shown (LT-23).
    fn lacks_room(&self, d: Region, win_em: u32, win_lines: u32) -> (r: bool)
        requires
            d !is Centre,
        ensures
            r == match d {
                Region::Right => win_em < shown_size(self@.now, Region::Left)
                    + self@.now.dock_size[d] + CENTRE_MIN_EM,
                Region::Left => win_em < self@.now.dock_size[d] + CENTRE_MIN_EM,
                _ => win_lines < self@.now.dock_size[d] + CENTRE_MIN_LINES,
            },
    {
        let size = u64::from(self.arena.dock_size(d));
        match d {
            Region::Right => {
                let left: u64 = match self.arena.dock_visibility(Region::Left) {
                    Visibility::Shown => u64::from(self.arena.dock_size(Region::Left)),
                    _ => 0,
                };
                u64::from(win_em) < left + size + u64::from(CENTRE_MIN_EM)
            },
            Region::Left => u64::from(win_em) < size + u64::from(CENTRE_MIN_EM),
            _ => u64::from(win_lines) < size + u64::from(CENTRE_MIN_LINES),
        }
    }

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
        let too_small = self.lacks_room(d, win_em, win_lines);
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

    /// Whether dock `d` is on screen in a window of `window_em` by
    /// `window_lines` whole text units (LT-59): drawn beside the centre or
    /// over it, or with a group of it filling the window by a zoom. The
    /// dock's button is lit, and its menu says "Hide", exactly then. Never
    /// for the centre, nor for a dock with no panel. Nothing changes here.
    pub fn dock_drawn(&self, d: Region, window_em: u32, window_lines: u32) -> (r: bool)
        ensures
            r == spec_dock_drawn(self@.now, d, window_em as nat, window_lines as nat),
            // LT-59 again, by what is drawn of the dock's tab groups (LT-27):
            // without a zoom each of them says whether the dock is drawn.
            d is Centre || !self@.now.roots.contains_key(d) ==> !r,
            d !is Centre && self@.now.zoomed is None ==> forall|g: NodeId| #[trigger]
                self@.now.is_group(g) && self@.now.region_of(g) == d ==> (r <==> !(draw_state(
                    self@.now,
                    g,
                    window_em as nat,
                    window_lines as nat,
                ) is Hidden)),
            // And under one, the zoomed group alone does.
            d !is Centre ==> (self@.now.zoomed matches Some(z) ==> (r <==> self@.now.region_of(z)
                == d)),
    {
        proof {
            use_type_invariant(self);
            let m = self@.now;
            assert forall|g: NodeId| #[trigger] m.is_group(g) implies m.roots.contains_key(
                m.region_of(g),
            ) by {
                m.lemma_region_root(g);
            }
        }
        if matches!(d, Region::Centre) || self.arena.root(d).is_none() {
            return false;
        }
        match self.arena.zoomed() {
            Some(z) => self.arena.region(z).same(d),
            None => self.dock_extent_of(d, window_em, window_lines).size > 0,
        }
    }

    /// What a press on dock `d`'s button does in a window of `window_em` by
    /// `window_lines` whole text units (LT-59, D491). It goes by what is
    /// drawn and not by what is stored: carried out by the edit that
    /// [`DockPress`] names, the answer shows a dock that is not drawn and
    /// puts away one that is, and no press ends a dock's auto-hide. It
    /// speaks of `d` alone: a left dock that comes in can make the right one
    /// yield (LT-23). Nothing changes here.
    pub fn dock_press(&self, d: Region, window_em: u32, window_lines: u32) -> (r: DockPress)
        ensures
            r == spec_dock_press(self@.now, d, window_em as nat, window_lines as nat),
            r is Refuse <==> d is Centre || !self@.now.roots.contains_key(d),
            // LT-59 again, by the stored visibility, with the centre's least
            // size, 30 em by 8 lines, in numbers.
            d !is Centre && self@.now.roots.contains_key(d) ==> {
                let m = self@.now;
                let room = match d {
                    Region::Left => window_em >= m.dock_size[Region::Left] + 30,
                    Region::Right => window_em >= m.dock_size[Region::Right] + 30 + (
                    if m.dock_visibility[Region::Left] is Shown {
                        m.dock_size[Region::Left]
                    } else {
                        0
                    }),
                    _ => window_lines >= m.dock_size[Region::Bottom] + 8,
                };
                let here = m.region_of(m.focus) == d;
                r == match (m.zoomed, m.dock_visibility[d]) {
                    (Some(z), v) => if m.region_of(z) != d {
                        DockPress::Focus
                    } else if v is Shown && room {
                        DockPress::Hide
                    } else {
                        DockPress::Leave
                    },
                    (None, Visibility::AutoHide) => if here {
                        DockPress::Leave
                    } else {
                        DockPress::Focus
                    },
                    (None, Visibility::Shown) => if room {
                        DockPress::Hide
                    } else if here {
                        DockPress::Leave
                    } else {
                        DockPress::Focus
                    },
                    (None, Visibility::Hidden) => if room {
                        DockPress::Show
                    } else {
                        DockPress::Focus
                    },
                }
            },
    {
        proof {
            use_type_invariant(self);
        }
        if matches!(d, Region::Centre) || self.arena.root(d).is_none() {
            return DockPress::Refuse;
        }
        let vis = self.arena.dock_visibility(d);
        let too_small = self.lacks_room(d, window_em, window_lines);
        if self.dock_drawn(d, window_em, window_lines) {
            if matches!(vis, Visibility::Shown) && !too_small {
                DockPress::Hide
            } else {
                DockPress::Leave
            }
        } else if matches!(vis, Visibility::Hidden) && self.arena.zoomed().is_none() && !too_small {
            DockPress::Show
        } else {
            DockPress::Focus
        }
    }
}

} // verus!
