// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The queries of the workspace. They change nothing (LT-1); each says what
//! it returns in terms of the model.
#[cfg(verus_only)]
use super::describe::is_preview_mark;
#[cfg(verus_only)]
use super::geometry::*;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::open::is_marked;
use super::util::get;
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::*;
use super::{
    CENTRE_MIN_EM, CENTRE_MIN_LINES, Drawn, Layout, Link, NodeId, NodeView, OpenedAs, PanelFacts,
    PanelId, Region, Visibility,
};
use vstd::prelude::*;

verus! {

/// A node as the shell reads it says what the model says of the node.
pub open spec fn node_view_matches(v: NodeView, k: KindModel) -> bool {
    match v {
        NodeView::Split { axis, children, weights } => k == (KindModel::Split {
            axis,
            children: children@,
            weights: weights@,
        }),
        NodeView::TabGroup { panels, active, collapsed } => k == (KindModel::TabGroup {
            panels: panels@,
            active: active as nat,
            collapsed,
        }),
    }
}

/// The size dock `d` takes from the centre: its stored size while it is
/// shown, and nothing otherwise.
pub open spec fn shown_size(m: LayoutModel, d: Region) -> nat {
    if m.dock_visibility[d] is Shown {
        m.dock_size[d]
    } else {
        0
    }
}

/// Dock `d` is shown but yields, because the window is too small to leave
/// the centre `CENTRE_MIN` (LT-23): the right dock when both side docks and
/// the centre's minimum width do not fit, the left dock when it alone and
/// that minimum do not fit, and the bottom dock when it and the centre's
/// minimum height do not fit. So the right dock yields before the left,
/// and no dock yields without need.
pub open spec fn yields(m: LayoutModel, d: Region, win_em: nat, win_lines: nat) -> bool {
    m.dock_visibility[d] is Shown && match d {
        Region::Right => win_em < shown_size(m, Region::Left) + shown_size(m, Region::Right)
            + CENTRE_MIN_EM,
        Region::Left => win_em < shown_size(m, Region::Left) + CENTRE_MIN_EM,
        Region::Bottom => win_lines < shown_size(m, Region::Bottom) + CENTRE_MIN_LINES,
        Region::Centre => false,
    }
}

/// How tab group `g` is drawn in a window of `win_em` by `win_lines` text
/// units (LT-27): `Hidden` in a hidden dock, in an auto-hide or yielded
/// dock that does not hold focus, or outside the zoomed group; `Strip` when
/// collapsed and not focused; `Full` otherwise. A node that is not a live
/// tab group is not drawn.
pub open spec fn draw_state(m: LayoutModel, g: NodeId, win_em: nat, win_lines: nat) -> Drawn {
    if !m.is_group(g) {
        Drawn::Hidden
    } else {
        let r = m.nodes[g].region;
        let dock_hidden = r !is Centre && (m.dock_visibility[r] is Hidden || ((
        m.dock_visibility[r] is AutoHide || yields(m, r, win_em, win_lines))
            && m.nodes[m.focus].region != r));
        let zoom_hidden = m.zoomed is Some && m.zoomed != Some(g);
        if dock_hidden || zoom_hidden {
            Drawn::Hidden
        } else if m.nodes[g].kind->collapsed && g != m.focus {
            Drawn::Strip
        } else {
            Drawn::Full
        }
    }
}

impl Layout {
    /// The root of region `r`, if it has a tree. The centre always has one.
    pub fn root(&self, r: Region) -> (res: Option<NodeId>)
        ensures
            res == (if self@.now.roots.contains_key(r) {
                Some(self@.now.roots[r])
            } else {
                None
            }),
    {
        self.arena.root(r)
    }

    /// The node `n`, or nothing when `n` is stale (LT-10).
    pub fn node(&self, n: NodeId) -> (res: Option<NodeView>)
        ensures
            res is Some <==> self@.now.nodes.contains_key(n),
            res matches Some(v) ==> node_view_matches(v, self@.now.nodes[n].kind),
    {
        if self.arena.is_group(n) {
            Some(
                NodeView::TabGroup {
                    panels: self.arena.tabs(n),
                    active: self.arena.active(n),
                    collapsed: self.arena.is_collapsed(n),
                },
            )
        } else if self.arena.is_split(n) {
            Some(
                NodeView::Split {
                    axis: self.arena.axis(n),
                    children: self.arena.children(n),
                    weights: self.arena.weights(n),
                },
            )
        } else {
            None
        }
    }

    /// The focused tab group.
    pub fn focus(&self) -> (res: NodeId)
        ensures
            res == self@.now.focus,
    {
        self.arena.focus()
    }

    /// The focused panel: the active panel of the focused group.
    pub fn focused_panel(&self) -> (res: PanelId)
        ensures
            res == self@.now.focused_panel(),
            self@.now.info.contains_key(res),
    {
        proof {
            use_type_invariant(self);
            self@.now.lemma_node(self@.now.focus);
            self@.now.lemma_tab(
                self@.now.focus,
                self@.now.nodes[self@.now.focus].kind->active as int,
            );
        }
        let f = self.arena.focus();
        let a = self.arena.active(f);
        get(&self.arena.tabs(f), a)
    }

    /// The zoomed tab group, if any.
    pub fn zoomed(&self) -> (res: Option<NodeId>)
        ensures
            res == self@.now.zoomed,
    {
        self.arena.zoomed()
    }

    /// The stored size of dock `d`, in em for a side dock and in lines for
    /// the bottom dock; 0 for the centre.
    pub fn dock_size(&self, d: Region) -> (res: u32)
        ensures
            d is Centre ==> res == 0,
            d !is Centre ==> res as nat == self@.now.dock_size[d],
    {
        match d {
            Region::Centre => 0,
            _ => self.arena.dock_size(d),
        }
    }

    /// The visibility of dock `d`; `Shown` for the centre.
    pub fn dock_visibility(&self, d: Region) -> (res: Visibility)
        ensures
            d is Centre ==> res is Shown,
            d !is Centre ==> res == self@.now.dock_visibility[d],
    {
        match d {
            Region::Centre => Visibility::Shown,
            _ => self.arena.dock_visibility(d),
        }
    }

    /// The facts of panel `p`, or nothing when `p` is not a panel of the
    /// workspace (LT-10). They never change while the panel lives (LT-11).
    pub fn facts(&self, p: PanelId) -> (res: Option<PanelFacts>)
        ensures
            res is Some <==> self@.now.info.contains_key(p),
            res matches Some(f) ==> f == self@.now.info[p].facts,
    {
        proof {
            use_type_invariant(self);
        }
        if self.arena.has_panel(p) {
            Some(self.arena.panel_facts(p))
        } else {
            None
        }
    }

    /// Whether `p` is a preview (LT-20): a live panel that a navigation
    /// panel opened as its preview, and that nothing has kept since. The
    /// shell draws its title as a preview's. A panel that is not of the
    /// workspace is none (LT-10), and neither is a timeline's thread panel
    /// (LT-30). Whether it is focused makes no difference (D99).
    pub fn is_preview(&self, p: PanelId) -> (r: bool)
        ensures
            r == (self@.now.info.contains_key(p) && is_preview_mark(self@.now.info[p].opened_by)),
            r <==> exists|by: PanelId| #[trigger] is_marked(self@.now, p, by, OpenedAs::Preview),
    {
        proof {
            use_type_invariant(self);
            if self@.now.info.contains_key(p) {
                if let Some((by, OpenedAs::Preview)) = self@.now.info[p].opened_by {
                    assert(is_marked(self@.now, p, by, OpenedAs::Preview));
                }
            }
        }
        self.arena.has_panel(p)
            && matches!(
            self.arena.panel_mark(p),
            Some((_, OpenedAs::Preview))
        )
    }

    /// The tab group that holds panel `p` (LT-13).
    pub fn group_of(&self, p: PanelId) -> (res: Option<NodeId>)
        ensures
            res is Some <==> self@.now.info.contains_key(p),
            res matches Some(g) ==> g == self@.now.group_of(p) && self@.now.is_group(g)
                && self@.now.tabs(g).contains(p),
    {
        proof {
            use_type_invariant(self);
            if self@.now.info.contains_key(p) {
                self@.now.lemma_panel(p);
            }
        }
        if self.arena.has_panel(p) {
            Some(self.arena.panel_group(p))
        } else {
            None
        }
    }

    /// The region of node `n` (LT-13).
    pub fn region_of(&self, n: NodeId) -> (res: Option<Region>)
        ensures
            res is Some <==> self@.now.nodes.contains_key(n),
            res matches Some(r) ==> r == self@.now.region_of(n),
    {
        if self.arena.is_live(n) {
            Some(self.arena.region(n))
        } else {
            None
        }
    }

    /// Every panel of the workspace, each once.
    pub fn panels(&self) -> (res: Vec<PanelId>)
        ensures
            res@.no_duplicates(),
            forall|p: PanelId| #[trigger] res@.contains(p) <==> self@.now.panels().contains(p),
    {
        proof {
            use_type_invariant(self);
        }
        self.arena.panel_ids()
    }

    /// The target and filter links.
    pub fn links(&self) -> (res: Vec<Link>)
        ensures
            self@.now.links == seq_set(res@),
    {
        self.arena.links()
    }

    /// The tab groups of region `r` in reading order: each exactly once, by
    /// the top and then the left edge of their rectangles (LT-21).
    pub fn reading_order(&self, r: Region) -> (res: Vec<NodeId>)
        ensures
            is_reading_order(self@.now, r, res@),
    {
        proof {
            use_type_invariant(self);
        }
        self.arena.reading_order(r)
    }

    /// How tab group `g` is drawn in a window of `win_em` by `win_lines`
    /// whole text units (LT-27). The focused group is always drawn in full.
    pub fn draw_state(&self, g: NodeId, win_em: u32, win_lines: u32) -> (res: Drawn)
        ensures
            res == draw_state(self@.now, g, win_em as nat, win_lines as nat),
            g == self@.now.focus ==> res is Full,
    {
        proof {
            use_type_invariant(self);
        }
        if !self.arena.is_group(g) {
            return Drawn::Hidden;
        }
        let r = self.arena.region(g);
        let focus = self.arena.focus();
        let dock_hidden = if matches!(r, Region::Centre) {
            false
        } else {
            let held = self.arena.region(focus).same(r);
            {
                match self.arena.dock_visibility(r) {
                    Visibility::Hidden => true,
                    Visibility::AutoHide => !held,
                    Visibility::Shown => {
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
                        let yielded = match r {
                            Region::Right => u64::from(win_em) < left + right + u64::from(
                                CENTRE_MIN_EM,
                            ),
                            Region::Left => u64::from(win_em) < left + u64::from(CENTRE_MIN_EM),
                            _ => u64::from(win_lines) < bottom + u64::from(CENTRE_MIN_LINES),
                        };
                        yielded && !held
                    },
                }
            }
        };
        let zoom_hidden = match self.arena.zoomed() {
            Some(z) => !z.same(g),
            None => false,
        };
        if dock_hidden || zoom_hidden {
            Drawn::Hidden
        } else if self.arena.is_collapsed(g) && !g.same(focus) {
            Drawn::Strip
        } else {
            Drawn::Full
        }
    }
}

} // verus!
