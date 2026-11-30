// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `Workspace` entity: it owns the core's [`Layout`], reconciles GPUI
//! elements from it after every edit, and turns each action into exactly one
//! `kyubi-core::layout` edit ([ui-and-keyboard.md](../../docs/ui-and-keyboard.md#reconcile-into-gpui-entities)).
//! It decides nothing about the layout itself (D8, D15, D17): where a panel
//! goes, which group takes focus and what is drawn are the core's answers.

use std::collections::HashMap;

use gpui::{
    AnyElement, Context, Entity, FocusHandle, Hsla, IntoElement, ParentElement, Pixels, Render,
    Role, SharedString, Styled, Subscription, Window, WindowAppearance, div, prelude::*, px,
    relative, rems,
};
use kyubi_core::appearance::{self, AppearanceMode, OsAppearance, ThemeMode};
use kyubi_core::layout::{
    Axis, Dest, Direction, Drawn, EditError, Layout, NodeId, NodeView, OpenKind, PanelId, Region,
    Side, Visibility,
};

use crate::actions::{self, RegionArg};
use crate::palette::Palette;
use crate::snapshot::{NodeSnap, PanelSnap, RegionSnap, WorkspaceSnap};
use crate::theme::Tokens;
use crate::views::ViewKind;
use crate::which_key::WhichKey;

/// One resize keystroke moves 5 % of the parent (ui-and-keyboard.md,
/// Weights and integer geometry).
const RESIZE_STEP: u32 = 500;

/// One window's workspace.
pub struct Workspace {
    layout: Layout,
    /// A focus handle per live panel, keyed by `PanelId`, so GPUI focus can
    /// follow the core's focus.
    focus_handles: HashMap<u64, FocusHandle>,
    /// The resolved theme mode (AP-1).
    mode: ThemeMode,
    tokens: Tokens,
    /// The last refused edit, shown in the status line.
    status: Option<SharedString>,
    /// How many edits have succeeded; snapshots report it.
    revision: u64,
    palette: Option<Entity<Palette>>,
    which_key: Entity<WhichKey>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    /// The classic default layout: the room list in the left dock and the
    /// start panel in the centre, built by core edits only.
    pub fn new(window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let mut layout = Layout::single(ViewKind::Start.key());
        // `insert` into the centre's only group replaces its start panel, and
        // moving the room list to the left dock leaves a fresh start panel in
        // the centre; both rules are the core's (WF-10, LT-4, LT-14).
        let centre = layout.focus();
        if let Ok(rooms) = layout.insert(ViewKind::RoomList.facts(), centre, 0) {
            let _moved = layout.move_panel(rooms, Dest::Region(Region::Left));
        }
        let which_key = cx.new(|cx| WhichKey::new(window, cx));
        let appearance = cx.observe_window_appearance(window, |this: &mut Self, window, cx| {
            this.apply_appearance(window, cx);
        });
        let mut this = Self {
            layout,
            focus_handles: HashMap::new(),
            mode: ThemeMode::Light,
            tokens: Tokens::for_mode(ThemeMode::Light),
            status: None,
            revision: 0,
            palette: None,
            which_key,
            _subscriptions: vec![appearance],
        };
        this.apply_appearance(window, cx);
        this.sync_focus(window, cx);
        this
    }

    /// Asks the core which theme mode to use and applies it (AP-1). The
    /// conversion from `WindowAppearance` is the only shell part; the setting
    /// is `system` until settings exist.
    fn apply_appearance(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let os = match window.appearance() {
            WindowAppearance::Light | WindowAppearance::VibrantLight => OsAppearance::Light,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => OsAppearance::Dark,
        };
        self.mode = appearance::resolve(AppearanceMode::System, os);
        self.tokens = Tokens::for_mode(self.mode);
        let component_mode = match self.mode {
            ThemeMode::Light => gpui_component::ThemeMode::Light,
            ThemeMode::Dark => gpui_component::ThemeMode::Dark,
        };
        gpui_component::Theme::change(component_mode, Some(window), cx);
        cx.notify();
    }

    /// The core's layout, for the automation endpoint and tests.
    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// The resolved theme mode.
    pub fn theme_mode(&self) -> ThemeMode {
        self.mode
    }

    /// How many edits have succeeded.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Why the last edit was refused, if the last edit was refused.
    pub fn refusal(&self) -> Option<String> {
        self.status.as_ref().map(ToString::to_string)
    }

    fn handle_for(&mut self, panel: PanelId, cx: &mut Context<'_, Self>) -> FocusHandle {
        self.focus_handles
            .entry(panel.raw())
            .or_insert_with(|| cx.focus_handle())
            .clone()
    }

    /// Gives GPUI focus to the core's focused panel, and forgets the handles
    /// of panels that no longer exist.
    fn sync_focus(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let live: Vec<u64> = self.layout.panels().iter().map(PanelId::raw).collect();
        self.focus_handles.retain(|raw, _| live.contains(raw));
        if self.palette.is_some() {
            return;
        }
        let handle = self.handle_for(self.layout.focused_panel(), cx);
        window.focus(&handle, cx);
    }

    /// Runs one core edit. On success the revision moves and focus follows
    /// the core; on refusal the layout is unchanged (LT-2) and the status line
    /// names the reason.
    fn edit<T>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        f: impl FnOnce(&mut Layout) -> Result<T, EditError>,
    ) {
        match f(&mut self.layout) {
            Ok(_) => {
                self.revision += 1;
                self.status = None;
            }
            Err(err) => self.status = Some(format!("Refused: {err:?}").into()),
        }
        self.sync_focus(window, cx);
        cx.notify();
    }

    fn focus_move(&mut self, dir: Direction, window: &mut Window, cx: &mut Context<'_, Self>) {
        // `keyboard.focus_enters_docks` defaults to true; settings come later.
        let moved = self.layout.focus_move(dir, true);
        if moved.is_some() {
            self.revision += 1;
            self.status = None;
        }
        self.sync_focus(window, cx);
        cx.notify();
    }

    fn split(&mut self, axis: Axis, window: &mut Window, cx: &mut Context<'_, Self>) {
        let group = self.layout.focus();
        let panel = self.layout.focused_panel();
        let Some(facts) = self.layout.facts(panel) else {
            return;
        };
        self.edit(window, cx, |l| l.split(group, axis, Side::After, facts));
    }

    /// Opens `kind` from the focused panel by the core's rules for where an
    /// open lands (LT-16, LT-19): an open context is focused, else a panel is
    /// made in the focused panel's target.
    fn open_view(&mut self, kind: ViewKind, window: &mut Window, cx: &mut Context<'_, Self>) {
        let from = self.layout.focused_panel();
        self.edit(window, cx, |l| l.open(from, kind.facts(), OpenKind::Target));
    }

    /// One `RESIZE_STEP` (5 % of the parent) toward `dir` (LT-41).
    fn resize_toward(&mut self, dir: Direction, window: &mut Window, cx: &mut Context<'_, Self>) {
        let g = self.layout.focus();
        self.edit(window, cx, |l| l.resize_toward(g, dir, RESIZE_STEP));
    }

    fn split_out(&mut self, axis: Axis, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        self.edit(window, cx, |l| l.split_out(panel, axis, Side::After));
    }

    /// The panel's region, as the core names it.
    fn region(arg: RegionArg) -> Region {
        match arg {
            RegionArg::Centre => Region::Centre,
            RegionArg::Left => Region::Left,
            RegionArg::Right => Region::Right,
            RegionArg::Bottom => Region::Bottom,
        }
    }

    fn dock(side: actions::Side) -> Region {
        match side {
            actions::Side::Left => Region::Left,
            actions::Side::Right => Region::Right,
            actions::Side::Bottom => Region::Bottom,
        }
    }

    fn open_palette(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.palette.is_some() {
            return;
        }
        let workspace = cx.entity().downgrade();
        let mode = self.mode;
        let palette = cx.new(|cx| Palette::new(workspace, mode, window, cx));
        palette.update(cx, |p, cx| p.focus(window, cx));
        self.palette = Some(palette);
        cx.notify();
    }

    /// Closes the palette and gives focus back to the core's focused panel.
    pub fn close_palette(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.palette = None;
        self.sync_focus(window, cx);
        cx.notify();
    }

    /// The semantic snapshot: every region, group and panel, and the focus.
    pub fn snapshot(&self) -> WorkspaceSnap {
        let regions = [Region::Centre, Region::Left, Region::Right, Region::Bottom]
            .into_iter()
            .map(|r| RegionSnap {
                region: region_name(r),
                visibility: match self.layout.dock_visibility(r) {
                    Visibility::Shown => "shown",
                    Visibility::Hidden => "hidden",
                    Visibility::AutoHide => "auto_hide",
                },
                size: self.layout.dock_size(r),
                tree: self.layout.root(r).and_then(|root| self.snap_node(root)),
            })
            .collect();
        WorkspaceSnap {
            appearance: match self.mode {
                ThemeMode::Light => "light",
                ThemeMode::Dark => "dark",
            },
            regions,
            focus_group: node_name(self.layout.focus()),
            focus_panel: self.layout.focused_panel().raw(),
            zoomed: self.layout.zoomed().map(node_name),
            revision: self.revision,
        }
    }

    fn snap_node(&self, id: NodeId) -> Option<NodeSnap> {
        Some(match self.layout.node(id)? {
            NodeView::Split {
                axis,
                children,
                weights,
            } => NodeSnap::Split {
                id: node_name(id),
                axis: match axis {
                    Axis::Horizontal => "horizontal",
                    Axis::Vertical => "vertical",
                },
                weights,
                children: children
                    .into_iter()
                    .filter_map(|c| self.snap_node(c))
                    .collect(),
            },
            NodeView::TabGroup {
                panels,
                active,
                collapsed,
            } => NodeSnap::TabGroup {
                id: node_name(id),
                panels: panels
                    .into_iter()
                    .map(|p| {
                        let kind = self.kind_of(p);
                        PanelSnap {
                            id: p.raw(),
                            view: kind.name(),
                            label: kind.title(),
                        }
                    })
                    .collect(),
                active,
                collapsed,
            },
        })
    }

    fn kind_of(&self, panel: PanelId) -> ViewKind {
        self.layout
            .facts(panel)
            .and_then(|f| ViewKind::from_key(f.context))
            .unwrap_or(ViewKind::Start)
    }

    fn render_node(
        &mut self,
        id: NodeId,
        win: (u32, u32),
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        match self.layout.node(id) {
            Some(NodeView::Split {
                axis,
                children,
                weights,
            }) => {
                let total: u32 = weights.iter().sum::<u32>().max(1);
                let mut split = div()
                    .flex()
                    .size_full()
                    .id(SharedString::from(format!("split-{}", node_name(id))));
                split = match axis {
                    Axis::Horizontal => split.flex_row(),
                    Axis::Vertical => split.flex_col(),
                };
                let border = self.tokens.border;
                let kids: Vec<AnyElement> = children
                    .into_iter()
                    .zip(weights)
                    .map(|(child, w)| {
                        // EX-1: the weight becomes a flex fraction; the integer
                        // geometry, not pixels, decides adjacency.
                        #[expect(
                            clippy::cast_precision_loss,
                            reason = "weights sum to at most 10 000, exact in f32"
                        )]
                        let share = relative(w as f32 / total as f32);
                        let cell = div().flex().overflow_hidden().border_color(border);
                        let cell = match axis {
                            Axis::Horizontal => cell.h_full().w(share),
                            Axis::Vertical => cell.w_full().h(share),
                        };
                        cell.child(self.render_node(child, win, cx))
                            .into_any_element()
                    })
                    .collect();
                split.children(kids).into_any_element()
            }
            Some(NodeView::TabGroup {
                panels,
                active,
                collapsed: _,
            }) => self.render_group(id, &panels, active, win, cx),
            None => div().into_any_element(),
        }
    }

    fn render_group(
        &mut self,
        id: NodeId,
        panels: &[PanelId],
        active: usize,
        win: (u32, u32),
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let t = self.tokens.clone();
        let focused = self.layout.focus() == id;
        let drawn = self.layout.draw_state(id, win.0, win.1);
        let group_name = node_name(id);
        if drawn == Drawn::Hidden {
            return div().into_any_element();
        }
        let tabs: Vec<AnyElement> = panels
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let kind = self.kind_of(*p);
                let is_active = i == active;
                div()
                    .id(SharedString::from(format!("tab-{}", p.raw())))
                    .role(Role::Tab)
                    .aria_label(kind.title())
                    .px_2()
                    .py_0p5()
                    .when(is_active, |d| {
                        d.bg(if focused { t.accent_bg } else { t.tab_active })
                            .text_color(t.fg)
                    })
                    .when(!is_active, |d| d.text_color(t.muted))
                    .child(kind.title())
                    .into_any_element()
            })
            .collect();
        let mut group = div()
            .id(SharedString::from(format!("group-{group_name}")))
            .role(Role::Group)
            .aria_label(format!("Tab group {group_name}"))
            .key_context("TabGroup")
            .flex()
            .flex_col()
            .size_full()
            .border_1()
            .border_color(if focused { t.accent } else { t.border });
        if drawn == Drawn::Strip {
            return group
                .child(
                    div()
                        .px_1()
                        .text_color(t.muted)
                        .child(format!("{} tabs", panels.len())),
                )
                .into_any_element();
        }
        let tab_bar = div()
            .id(SharedString::from(format!("tabs-{group_name}")))
            .role(Role::TabList)
            .flex()
            .flex_row()
            .gap_1()
            .bg(if focused {
                t.tab_bar_focused
            } else {
                t.tab_bar
            })
            .children(tabs);
        group = group.child(tab_bar);
        if let Some(panel) = panels.get(active).copied() {
            let kind = self.kind_of(panel);
            let handle = self.handle_for(panel, cx);
            let body = div()
                .id(SharedString::from(format!("panel-{}", panel.raw())))
                .role(Role::TabPanel)
                .aria_label(kind.title())
                .key_context(
                    gpui::KeyContext::parse(&format!(
                        "Panel view={} {}",
                        kind.name(),
                        kind.key_context()
                    ))
                    .unwrap_or_default(),
                )
                .track_focus(&handle)
                .flex()
                .flex_col()
                .gap_1()
                .p_3()
                .flex_grow(1.)
                .text_color(t.fg)
                .children(kind.empty_state().iter().enumerate().map(|(i, line)| {
                    div()
                        .when(i == 0, gpui::Styled::text_lg)
                        .when(i > 0, |d| d.text_color(t.muted).text_sm())
                        .child(*line)
                }));
            group = group.child(body);
        }
        group.into_any_element()
    }

    fn render_dock(
        &mut self,
        r: Region,
        win: (u32, u32),
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        let root = self.layout.root(r)?;
        if self.layout.dock_visibility(r) == Visibility::Hidden {
            return None;
        }
        let size = self.layout.dock_size(r);
        let tree = self.render_node(root, win, cx);
        let dock = div()
            .id(SharedString::from(format!("region-{}", region_name(r))))
            .role(Role::Region)
            .aria_label(format!("{} dock", region_name(r)))
            .flex()
            .flex_shrink_0()
            .bg(self.tokens.dock_bg);
        // EX-1: text units become rems.
        #[expect(
            clippy::cast_precision_loss,
            reason = "dock sizes are at most 120 text units, exact in f32"
        )]
        let dock = match r {
            Region::Bottom => dock.w_full().h(rems(size as f32 * 1.5)),
            _ => dock.h_full().w(rems(size as f32)),
        };
        Some(dock.child(tree).into_any_element())
    }
}

/// `index.generation`, the form snapshots use for a node.
pub fn node_name(id: NodeId) -> String {
    format!("{}.{}", id.index(), id.generation())
}

/// The region's name in snapshots and IDs.
pub fn region_name(r: Region) -> &'static str {
    match r {
        Region::Centre => "centre",
        Region::Left => "left",
        Region::Right => "right",
        Region::Bottom => "bottom",
    }
}

/// The window's size in whole text units, as `draw_state` takes it (EX-1).
fn window_units(window: &Window) -> (u32, u32) {
    let size = window.viewport_size();
    let rem: Pixels = window.rem_size();
    let rem = f32::from(rem).max(1.0);
    let em = (f32::from(size.width) / rem).floor().clamp(0.0, 100_000.0);
    let lines = (f32::from(size.height) / (rem * 1.5))
        .floor()
        .clamp(0.0, 100_000.0);
    // Clamped above, so the casts cannot truncate a meaningful value.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0..=100000 just above"
    )]
    (em as u32, lines as u32)
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let win = window_units(window);
        let t = self.tokens.clone();
        let left = self.render_dock(Region::Left, win, cx);
        let right = self.render_dock(Region::Right, win, cx);
        let bottom = self.render_dock(Region::Bottom, win, cx);
        let centre_root = self.layout.root(Region::Centre);
        let centre = centre_root.map(|root| self.render_node(root, win, cx));
        let status: SharedString = self.status.clone().unwrap_or_else(|| {
            let region = self
                .layout
                .region_of(self.layout.focus())
                .map_or("centre", region_name);
            format!(
                "{region}  {}",
                self.kind_of(self.layout.focused_panel()).title()
            )
            .into()
        });
        let focus_colour: Hsla = t.accent;
        div()
            .id("workspace")
            .role(Role::Application)
            .aria_label("kyubi")
            .key_context("Workspace")
            .size_full()
            .flex()
            .flex_col()
            .bg(t.bg)
            .text_color(t.fg)
            .text_sm()
            .on_action(cx.listener(|this, _: &actions::FocusLeft, w, cx| {
                this.focus_move(Direction::Left, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::FocusDown, w, cx| {
                this.focus_move(Direction::Down, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::FocusUp, w, cx| {
                this.focus_move(Direction::Up, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::FocusRight, w, cx| {
                this.focus_move(Direction::Right, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ToggleDockFocus, w, cx| {
                this.edit(w, cx, Layout::toggle_dock_focus);
            }))
            .on_action(cx.listener(|this, _: &actions::SplitRight, w, cx| {
                this.split(Axis::Horizontal, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::SplitDown, w, cx| {
                this.split(Axis::Vertical, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::SplitOutRight, w, cx| {
                this.split_out(Axis::Horizontal, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::SplitOutDown, w, cx| {
                this.split_out(Axis::Vertical, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::SwapNext, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.swap_next(g));
            }))
            .on_action(cx.listener(|this, _: &actions::FlipAxis, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.flip_axis(g));
            }))
            .on_action(cx.listener(|this, _: &actions::RotateForward, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.rotate(g, true));
            }))
            .on_action(cx.listener(|this, _: &actions::RotateBack, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.rotate(g, false));
            }))
            .on_action(cx.listener(|this, _: &actions::Close, w, cx| {
                let p = this.layout.focused_panel();
                this.edit(w, cx, |l| l.close(p));
            }))
            .on_action(cx.listener(|this, _: &actions::CloseGroup, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.close_group(g));
            }))
            .on_action(cx.listener(|this, _: &actions::CloseOtherTabs, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.close_other_tabs(g));
            }))
            .on_action(cx.listener(|this, _: &actions::CloseOthers, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.close_others(g));
            }))
            .on_action(cx.listener(|this, _: &actions::ToggleZoom, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.toggle_zoom(g));
            }))
            .on_action(cx.listener(|this, _: &actions::Collapse, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.collapse(g));
            }))
            .on_action(cx.listener(|this, _: &actions::Equalize, w, cx| {
                let r = this
                    .layout
                    .region_of(this.layout.focus())
                    .unwrap_or(Region::Centre);
                this.edit(w, cx, |l| l.equalize(r));
            }))
            .on_action(cx.listener(|this, a: &actions::FocusDock, w, cx| {
                let d = Self::dock(a.side);
                this.edit(w, cx, |l| l.focus_dock(d));
            }))
            .on_action(cx.listener(|this, a: &actions::ToggleDock, w, cx| {
                let d = Self::dock(a.side);
                this.edit(w, cx, |l| l.toggle_dock(d));
            }))
            .on_action(cx.listener(|this, a: &actions::ToggleDockAutoHide, w, cx| {
                let d = Self::dock(a.side);
                this.edit(w, cx, |l| l.toggle_dock_auto_hide(d));
            }))
            .on_action(cx.listener(|this, _: &actions::Merge, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.merge_previous(g));
            }))
            .on_action(cx.listener(|this, _: &actions::FocusPreviousGroup, w, cx| {
                this.edit(w, cx, Layout::focus_previous);
            }))
            .on_action(cx.listener(|this, _: &actions::FocusNext, w, cx| {
                this.edit(w, cx, |l| l.focus_cycle(true));
            }))
            .on_action(cx.listener(|this, _: &actions::FocusPrev, w, cx| {
                this.edit(w, cx, |l| l.focus_cycle(false));
            }))
            .on_action(cx.listener(|this, _: &actions::NextTab, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.activate_relative(g, true));
            }))
            .on_action(cx.listener(|this, _: &actions::PrevTab, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.activate_relative(g, false));
            }))
            .on_action(cx.listener(|this, _: &actions::Restore, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.restore(g));
            }))
            .on_action(cx.listener(|this, _: &actions::Narrower, w, cx| {
                this.resize_toward(Direction::Left, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Wider, w, cx| {
                this.resize_toward(Direction::Right, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Shorter, w, cx| {
                this.resize_toward(Direction::Up, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Taller, w, cx| {
                this.resize_toward(Direction::Down, w, cx);
            }))
            .on_action(cx.listener(|this, a: &actions::ResizeDock, w, cx| {
                let (d, delta) = (Self::dock(a.side), a.delta);
                this.edit(w, cx, |l| l.resize_dock(d, delta));
            }))
            .on_action(cx.listener(|this, a: &actions::MoveToRegion, w, cx| {
                let (p, r) = (this.layout.focused_panel(), Self::region(a.region));
                this.edit(w, cx, |l| l.move_panel(p, Dest::Region(r)));
            }))
            .on_action(cx.listener(|this, a: &actions::MoveGroupToRegion, w, cx| {
                let (g, r) = (this.layout.focus(), Self::region(a.region));
                this.edit(w, cx, |l| l.move_group(g, Dest::Region(r)));
            }))
            .on_action(cx.listener(|this, _: &actions::OpenRoomList, w, cx| {
                this.open_view(ViewKind::RoomList, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::OpenAccountManager, w, cx| {
                this.open_view(ViewKind::AccountManager, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::OpenSettings, w, cx| {
                this.open_view(ViewKind::Settings, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::OpenLog, w, cx| {
                this.open_view(ViewKind::Log, w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &actions::palette::Open, w, cx| this.open_palette(w, cx)),
            )
            .on_action(cx.listener(|_, _: &actions::Quit, _, cx| cx.quit()))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_grow(1.)
                    .min_h_0()
                    .children(left)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_grow(1.)
                            .min_w_0()
                            .child(
                                div()
                                    .id("region-centre")
                                    .role(Role::Region)
                                    .aria_label("centre")
                                    .flex()
                                    .flex_grow(1.)
                                    .min_h_0()
                                    .children(centre),
                            )
                            .children(bottom),
                    )
                    .children(right),
            )
            .child(
                div()
                    .id("status-line")
                    .role(Role::Status)
                    .aria_label("status")
                    .px_2()
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .border_t_1()
                    .border_color(focus_colour)
                    .text_color(t.muted)
                    .child(status),
            )
            .child(self.which_key.clone())
            .children(self.palette.clone())
    }
}
