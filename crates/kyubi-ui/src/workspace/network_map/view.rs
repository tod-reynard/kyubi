// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Layout chrome, structured header bar, Obsidian-style Display & Forces
//! popover, occluded floating canvas HUDs, visual legend, right-hand node
//! inspector, and window-bar button for the 2D profile network map
//! ([D1070](../../../../docs/architecture.md#decision-records);
//! [plans/network-map.md](../../../../docs/plans/network-map.md)).
//!
//! Every control carries a stable ID, role, `aria_label` and `accessibility_id`
//! with zero Matrix identifiers (D25, D92), and every click dispatches a named
//! `network_map::*` or `tasks::*` action (D200).

use std::fmt::Write as _;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, Context, Div, FontWeight, Hsla, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _,
    div, px,
};
use kyubi_core::layout::PanelId;
use kyubi_core::network_map::{
    ActivityWindow, GraphNode, LabelMode, NodeKind, NodeRef, SizeMode, SpaceEdgeKind,
};

use super::actions::{
    AdjustForce, BurstSignals, CancelChooseAccount, ClearSelection, Fit, ForceParamArg, LabelsArg,
    NodeKindArg, OpenSelected, OpenSelectedAs, ResetForces, ResetLayout, SelectNode,
    SetAccountFilter, SetLabels, SetPeopleCaps, SetSizeMode, SetWindow, SizeModeArg, SyncMembers,
    Toggle, ToggleControls, ToggleHierarchy, ToggleHulls, ToggleInspector, ToggleLegend,
    TogglePeople, TogglePin, ToggleSignals, WindowArg, ZoomIn, ZoomOut,
};
use super::{format_rate, node_kind_name};
use crate::a11y::Pressable as _;
use crate::accounts::Reader;
use crate::assets::{Icon, icon};
use crate::scroll::scrolled;
use crate::theme::shape::Depth as _;
use crate::theme::{
    OUTLINE, PILL, RADIUS_CONTROL, RADIUS_OVERLAY, RADIUS_SMALL, fonts, scaled, spaced,
};
use crate::workspace::Workspace;
use crate::workspace::tasks::actions::Open as OpenTasks;
use crate::workspace::timeline_view::click_all;

/// Width of the right-hand node inspector sidebar, in design pixels.
const INSPECTOR_WIDTH: f32 = 280.0;
/// Width of the floating Display & Forces popover, in design pixels.
const CONTROLS_WIDTH: f32 = 276.0;

impl Workspace {
    /// Renders the window bar button that toggles the 2D network map (`Icon::Globe`).
    pub(in super::super) fn render_network_map_button(&self) -> Stateful<Div> {
        self.bar_button(
            "kyubi.bar.network_map".to_owned(),
            Icon::Globe,
            "Network map",
            self.network_map_is_open(),
            Box::new(Toggle),
        )
    }

    /// Renders the `ViewKind::NetworkMap` panel body (header + canvas + HUD + inspector).
    pub(in super::super) fn render_network_map(
        &self,
        panel: PanelId,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let p = panel.raw();
        let t = &self.tokens;
        let nm = &self.network_map;
        let base = format!("kyubi.panel.network_map.{p}");

        let empty_notice = nm.graph.nodes.is_empty().then(|| {
            let msg = if self.live_accounts().is_empty() {
                "No accounts connected in this profile yet"
            } else if nm.account_filter.is_some() {
                "No locally synced rooms match this account filter"
            } else {
                "No locally synced rooms or spaces in this profile yet"
            };
            div()
                .id(SharedString::from(format!("network-map-{p}-empty")))
                .role(Role::Status)
                .aria_label(msg)
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .px(scaled(16.))
                        .py(spaced(10.))
                        .rounded(RADIUS_OVERLAY)
                        .bg(t.overlay)
                        .border(OUTLINE)
                        .border_color(t.divider)
                        .floats()
                        .text_size(scaled(12.5))
                        .text_color(t.text_muted)
                        .child(msg),
                )
        });

        let controls_popover = nm
            .controls_open
            .then(|| self.render_network_controls_popover(p, &base));

        let canvas_pane = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(t.surface)
            .child(self.render_network_canvas(p, cx))
            .children(empty_notice)
            .child(self.render_network_hud_stats(p))
            .children(controls_popover)
            .child(self.render_network_hud_legend(p, &base))
            .child(self.render_network_hud_zoom(p, &base));

        let inspector = nm
            .inspector_open
            .then(|| self.render_network_inspector(p, &base));

        div()
            .size_full()
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .child(self.render_network_toolbar(p, &base))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .child(canvas_pane)
                    .children(inspector),
            )
            .into_any_element()
    }

    /// Clean single-row header bar: segmented account & window controls on the
    /// left; member-list task trigger, Display & Forces popover toggle, and
    /// Inspector toggle on the right.
    fn render_network_toolbar(&self, p: u64, base: &str) -> Div {
        let t = &self.tokens;
        let nm = &self.network_map;
        let live = self.live_accounts();

        let accounts_group = (live.len() > 1).then(|| {
            let all = self
                .nm_segment(
                    p,
                    format!("{base}.account.all"),
                    "All accounts".to_owned(),
                    nm.account_filter.is_none(),
                    Box::new(SetAccountFilter { account: None }),
                )
                .role(Role::Tab)
                .child("All");
            let each = live.iter().map(|&idx| {
                self.nm_segment(
                    p,
                    format!("{base}.account.{}", idx + 1),
                    self.account_name(idx, Reader::Tree),
                    nm.account_filter == Some(idx),
                    Box::new(SetAccountFilter {
                        account: Some(idx + 1),
                    }),
                )
                .role(Role::Tab)
                .child(self.account_face(idx, 13.))
                .child(crate::emoji::text(self.account_name(idx, Reader::Eye)))
            });
            self.nm_segment_track()
                .id(SharedString::from(format!("network-map-{p}-accounts")))
                .role(Role::TabList)
                .aria_label("Filter network map by account")
                .child(all)
                .children(each)
        });

        let windows = [
            (ActivityWindow::Hours24, WindowArg::Hours24, "24h"),
            (ActivityWindow::Days7, WindowArg::Days7, "7d"),
            (ActivityWindow::Days30, WindowArg::Days30, "30d"),
            (ActivityWindow::All, WindowArg::All, "All"),
        ]
        .map(|(win, arg, label)| {
            self.nm_segment(
                p,
                format!("{base}.window.{}", label.to_lowercase()),
                format!("Activity window {label}"),
                nm.window == win,
                Box::new(SetWindow { window: arg }),
            )
            .child(label)
        });
        let window_group = self.nm_segment_track().children(windows);

        let snap = self.network_map_snap();
        let unsynced_members = snap
            .members_total_rooms
            .saturating_sub(snap.members_synced_rooms);
        let member_sync_btn = if nm.syncing_members {
            Some(
                self.nm_toolbar_button(
                    p,
                    format!("{base}.sync_members.tasks"),
                    "Open Tasks to view or cancel the member-list fetch".to_owned(),
                    true,
                    Box::new(OpenTasks),
                )
                .child(icon(Icon::Tasks, 13.).text_color(t.link))
                .child(format!(
                    "Fetching {}/{}",
                    nm.sync_members_done,
                    nm.sync_members_total.max(1)
                )),
            )
        } else if unsynced_members > 0 {
            Some(
                self.nm_toolbar_button(
                    p,
                    format!("{base}.sync_members"),
                    format!("Fetch full member lists for {unsynced_members} rooms"),
                    false,
                    Box::new(SyncMembers),
                )
                .child(icon(Icon::Members, 13.).text_color(t.text_muted))
                .child(format!("Fetch members ({unsynced_members})")),
            )
        } else {
            None
        };

        let controls_btn = self
            .nm_toolbar_button(
                p,
                format!("{base}.controls.toggle"),
                if nm.controls_open {
                    "Hide display and force controls".to_owned()
                } else {
                    "Show display and force controls".to_owned()
                },
                nm.controls_open,
                Box::new(ToggleControls),
            )
            .child(icon(Icon::Settings, 13.).text_color(if nm.controls_open {
                t.text
            } else {
                t.text_muted
            }))
            .child("Display & Forces");

        let inspector_btn = self
            .nm_toolbar_button(
                p,
                format!("{base}.inspector.toggle"),
                if nm.inspector_open {
                    "Hide inspector".to_owned()
                } else {
                    "Show inspector".to_owned()
                },
                nm.inspector_open,
                Box::new(ToggleInspector),
            )
            .child(icon(Icon::Sidebar, 13.).text_color(if nm.inspector_open {
                t.text
            } else {
                t.text_muted
            }))
            .child("Inspector");

        div()
            .flex_none()
            .px(scaled(10.))
            .py(spaced(6.))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(scaled(8.))
            .bg(t.background)
            .border_b(OUTLINE)
            .border_color(t.divider)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(scaled(8.))
                    .children(accounts_group)
                    .child(window_group),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(6.))
                    .children(member_sync_btn)
                    .child(controls_btn)
                    .child(inspector_btn),
            )
    }

    /// Floating Obsidian-style Display & Forces panel anchored top-right over
    /// the canvas (occluded so pointer interaction never bleeds into the graph).
    fn render_network_controls_popover(&self, p: u64, base: &str) -> Stateful<Div> {
        let t = &self.tokens;
        let nm = &self.network_map;
        let cfg = nm.force_config();

        let size_segments = [
            (SizeMode::Dual, SizeModeArg::Dual, "dual", "Dual"),
            (
                SizeMode::Members,
                SizeModeArg::Members,
                "members",
                "Members",
            ),
            (
                SizeMode::Activity,
                SizeModeArg::Activity,
                "activity",
                "Activity",
            ),
        ]
        .map(|(mode, arg, slug, title)| {
            self.nm_segment(
                p,
                format!("{base}.size.{slug}"),
                format!("Size rooms by {title}"),
                nm.size_mode == mode,
                Box::new(SetSizeMode { mode: arg }),
            )
            .flex_1()
            .justify_center()
            .child(title)
        });

        let label_segments = [
            (LabelMode::Auto, LabelsArg::Auto, "auto", "Auto"),
            (LabelMode::All, LabelsArg::All, "all", "All"),
            (LabelMode::None, LabelsArg::None, "none", "Off"),
        ]
        .map(|(mode, arg, slug, title)| {
            self.nm_segment(
                p,
                format!("{base}.labels.{slug}"),
                format!("Canvas labels: {title}"),
                nm.labels == mode,
                Box::new(SetLabels { labels: arg }),
            )
            .flex_1()
            .justify_center()
            .child(title)
        });

        let per_room_next_down = nm.max_people_per_room.saturating_sub(25);
        let per_room_next_up = (nm.max_people_per_room + 25).min(5000);
        let total_step = if nm.max_people_total >= 2000 {
            500
        } else {
            250
        };
        let total_next_down = nm.max_people_total.saturating_sub(total_step);
        let total_next_up = (nm.max_people_total + total_step).min(20_000);

        let body = div()
            .id(SharedString::from(format!("network-map-{p}-controls-body")))
            .p(scaled(12.))
            .flex()
            .flex_col()
            .gap(scaled(10.))
            // Display section
            .child(self.controls_section_title("Display"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(scaled(4.))
                    .child(
                        div()
                            .text_size(scaled(11.))
                            .text_color(t.text_muted)
                            .child("Room sizing"),
                    )
                    .child(self.nm_segment_track().w_full().children(size_segments)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(scaled(4.))
                    .child(
                        div()
                            .text_size(scaled(11.))
                            .text_color(t.text_muted)
                            .child("Labels"),
                    )
                    .child(self.nm_segment_track().w_full().children(label_segments)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(scaled(6.))
                    .child(self.nm_switch_row(
                        p,
                        format!("{base}.layer.hierarchy"),
                        "Space hierarchy",
                        nm.show_hierarchy,
                        Box::new(ToggleHierarchy),
                    ))
                    .child(self.nm_switch_row(
                        p,
                        format!("{base}.layer.hulls"),
                        "Space hulls",
                        nm.show_hulls,
                        Box::new(ToggleHulls),
                    ))
                    .child(self.nm_switch_row(
                        p,
                        format!("{base}.layer.people"),
                        "People",
                        nm.show_people,
                        Box::new(TogglePeople),
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(scaled(6.))
                            .child(
                                self.nm_switch_row(
                                    p,
                                    format!("{base}.layer.signals"),
                                    if nm.reduced_motion {
                                        "Signals (reduced motion)"
                                    } else {
                                        "Live signals"
                                    },
                                    nm.live_signals && !nm.reduced_motion,
                                    Box::new(ToggleSignals),
                                )
                                .flex_1(),
                            )
                            .when(!nm.reduced_motion, |d| {
                                d.child(
                                    self.nm_icon_pill(
                                        p,
                                        format!("{base}.layer.burst"),
                                        "Burst sample message signals".to_owned(),
                                        Box::new(BurstSignals),
                                    )
                                    .child(icon(Icon::Play, 11.).text_color(t.text_muted)),
                                )
                            }),
                    ),
            )
            // People limits
            .child(div().w_full().border_t(OUTLINE).border_color(t.divider))
            .child(self.controls_section_title("People limits"))
            .child(self.nm_cap_stepper(
                p,
                &format!("{base}.cap.room"),
                "Per room",
                nm.max_people_per_room,
                5000,
                Box::new(SetPeopleCaps {
                    per_room: Some(per_room_next_down),
                    total: None,
                }),
                Box::new(SetPeopleCaps {
                    per_room: Some(per_room_next_up),
                    total: None,
                }),
                Box::new(SetPeopleCaps {
                    per_room: Some(5000),
                    total: None,
                }),
            ))
            .child(self.nm_cap_stepper(
                p,
                &format!("{base}.cap.total"),
                "Total shown",
                nm.max_people_total,
                20_000,
                Box::new(SetPeopleCaps {
                    per_room: None,
                    total: Some(total_next_down),
                }),
                Box::new(SetPeopleCaps {
                    per_room: None,
                    total: Some(total_next_up),
                }),
                Box::new(SetPeopleCaps {
                    per_room: None,
                    total: Some(20_000),
                }),
            ))
            // Forces section (Obsidian / d3-force knobs)
            .child(div().w_full().border_t(OUTLINE).border_color(t.divider))
            .child(self.controls_section_title("Forces"))
            .child(self.nm_force_row(
                p,
                &format!("{base}.force.center"),
                "Center force",
                format!("{:.2}", cfg.center_strength * 10.0),
                (cfg.center_strength / 0.20).clamp(0.0, 1.0),
                ForceParamArg::Center,
            ))
            .child(self.nm_force_row(
                p,
                &format!("{base}.force.repel"),
                "Repel force",
                format!("{:.1}×", cfg.repel_strength),
                ((cfg.repel_strength - 0.2) / 2.8).clamp(0.0, 1.0),
                ForceParamArg::Repel,
            ))
            .child(self.nm_force_row(
                p,
                &format!("{base}.force.link_strength"),
                "Link force",
                format!("{:.1}×", cfg.link_strength),
                ((cfg.link_strength - 0.2) / 2.8).clamp(0.0, 1.0),
                ForceParamArg::LinkStrength,
            ))
            .child(self.nm_force_row(
                p,
                &format!("{base}.force.link_distance"),
                "Link distance",
                format!("{:.2}×", cfg.link_distance),
                ((cfg.link_distance - 0.4) / 2.0).clamp(0.0, 1.0),
                ForceParamArg::LinkDistance,
            ))
            .child(self.nm_force_row(
                p,
                &format!("{base}.force.spacing"),
                "Node spacing",
                format!("{:.0} px", cfg.collide_padding),
                (cfg.collide_padding / 20.0).clamp(0.0, 1.0),
                ForceParamArg::Spacing,
            ))
            // Footer actions
            .child(div().w_full().border_t(OUTLINE).border_color(t.divider))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(6.))
                    .child(
                        self.nm_toolbar_button(
                            p,
                            format!("{base}.reset_layout"),
                            "Unpin all nodes, re-seed positions, and fit graph".to_owned(),
                            false,
                            Box::new(ResetLayout),
                        )
                        .flex_1()
                        .justify_center()
                        .child(icon(Icon::Refresh, 12.).text_color(t.text_muted))
                        .child("Reset layout"),
                    )
                    .child(
                        self.nm_toolbar_button(
                            p,
                            format!("{base}.reset_forces"),
                            "Restore default physics force settings".to_owned(),
                            false,
                            Box::new(ResetForces),
                        )
                        .flex_1()
                        .justify_center()
                        .child(icon(Icon::Reset, 12.).text_color(t.text_muted))
                        .child("Reset forces"),
                    ),
            );

        div()
            .id(SharedString::from(format!("network-map-{p}-controls")))
            .role(Role::Region)
            .aria_label("Network map display and force controls")
            .absolute()
            .top(scaled(10.))
            .right(scaled(10.))
            .occlude()
            .w(scaled(CONTROLS_WIDTH))
            .max_h(gpui::relative(0.82))
            .rounded(RADIUS_OVERLAY)
            .bg(t.overlay.opacity(if t.high_contrast { 0.99 } else { 0.96 }))
            .border(OUTLINE)
            .border_color(t.divider)
            .floats()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(scrolled(
                format!("network-map-{p}-controls-scroll"),
                div().flex_1().min_h_0(),
                body,
            ))
    }

    fn render_network_hud_stats(&self, p: u64) -> Stateful<Div> {
        let t = &self.tokens;
        let snap = self.network_map_snap();
        let observed = self.network_map.observed_people;
        let people_text = if snap.show_people && observed > snap.people {
            format!("{}/{} people", snap.people, observed)
        } else {
            format!("{} people", snap.people)
        };
        let mut summary = format!(
            "{} spaces · {} rooms · {people_text}",
            snap.spaces, snap.rooms
        );
        let (lines, drawn) = self.network_map.lines();
        if drawn < lines {
            let _written = write!(summary, " · {drawn}/{lines} lines");
        }
        div()
            .id(SharedString::from(format!("network-map-{p}-stats")))
            .role(Role::Status)
            .aria_label(summary.clone())
            .absolute()
            .top(scaled(10.))
            .left(scaled(10.))
            .occlude()
            .px(scaled(10.))
            .py(spaced(5.))
            .rounded(RADIUS_OVERLAY)
            .bg(t.overlay.opacity(if t.high_contrast { 0.98 } else { 0.88 }))
            .border(OUTLINE)
            .border_color(t.divider)
            .floats()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .text_size(scaled(11.))
            .font_family(fonts::code())
            .text_color(t.text_muted)
            .child(summary)
            .when(snap.show_people && observed > snap.people, |d| {
                d.child(
                    div()
                        .px(scaled(5.))
                        .py(spaced(1.))
                        .rounded(RADIUS_SMALL)
                        .bg(t.surface_raised)
                        .text_size(scaled(10.))
                        .text_color(t.text_muted)
                        .child("capped"),
                )
            })
            .when(snap.activity_partial, |d| {
                d.child(
                    div()
                        .px(scaled(5.))
                        .py(spaced(1.))
                        .rounded(RADIUS_SMALL)
                        .bg(t.surface_raised)
                        .text_size(scaled(10.))
                        .text_color(t.text_muted)
                        .child("local history"),
                )
            })
            .when(
                !snap.syncing_members && snap.members_synced_rooms < snap.members_total_rooms,
                |d| {
                    d.child(
                        div()
                            .px(scaled(5.))
                            .py(spaced(1.))
                            .rounded(RADIUS_SMALL)
                            .bg(t.surface_raised)
                            .text_size(scaled(10.))
                            .text_color(t.text_muted)
                            .child(format!(
                                "{}/{} member lists",
                                snap.members_synced_rooms, snap.members_total_rooms
                            )),
                    )
                },
            )
    }

    fn render_network_hud_legend(&self, p: u64, base: &str) -> Div {
        let t = &self.tokens;
        let open = self.network_map.legend_open;
        let toggle = self
            .nm_toolbar_button(
                p,
                format!("{base}.legend"),
                if open {
                    "Hide visual legend".to_owned()
                } else {
                    "Show visual legend".to_owned()
                },
                open,
                Box::new(ToggleLegend),
            )
            .bg(t.overlay.opacity(if t.high_contrast { 0.98 } else { 0.9 }))
            .floats()
            .child(
                icon(
                    if open {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    },
                    12.,
                )
                .text_color(t.text_muted),
            )
            .child("Legend");

        let card = open.then(|| {
            let swatch_row = |swatch: Div, label: &'static str, desc: &'static str| {
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(8.))
                    .text_size(scaled(11.))
                    .child(
                        div()
                            .w(scaled(16.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(swatch),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.text)
                            .child(label),
                    )
                    .child(div().text_color(t.text_muted).child(desc))
            };
            div()
                .id(SharedString::from(format!("network-map-{p}-legend-card")))
                .p(scaled(11.))
                .rounded(RADIUS_OVERLAY)
                .bg(t.overlay.opacity(if t.high_contrast { 0.98 } else { 0.95 }))
                .border(OUTLINE)
                .border_color(t.divider)
                .floats()
                .flex()
                .flex_col()
                .gap(scaled(6.))
                .child(swatch_row(
                    div()
                        .size(scaled(11.))
                        .rounded(px(2.5))
                        .border(px(1.5))
                        .border_color(t.accent)
                        .bg(t.accent.opacity(0.2)),
                    "Hexagon",
                    "Matrix space",
                ))
                .child(swatch_row(
                    div()
                        .size(scaled(11.))
                        .rounded(px(3.0))
                        .border(px(1.5))
                        .border_color(t.link)
                        .bg(t.link.opacity(0.35)),
                    "Square",
                    "Room (outer = members, core = msgs/day)",
                ))
                .child(swatch_row(
                    div().size(scaled(8.)).rounded(PILL).bg(t.text_muted),
                    "Circle",
                    "Locally observed person",
                ))
                .child(swatch_row(
                    div()
                        .size(scaled(11.))
                        .rounded(px(3.0))
                        .border(px(1.5))
                        .border_color(t.text)
                        .bg(t.surface_raised),
                    "Framed chip",
                    "Your profile account (dashed = paused)",
                ))
                .child(swatch_row(
                    div().w(scaled(14.)).h(px(2.0)).bg(t.link),
                    "Solid arc",
                    "Canonical parent space",
                ))
                .child(swatch_row(
                    div()
                        .w(scaled(14.))
                        .h(px(2.0))
                        .border_t(px(1.5))
                        .border_color(t.text_muted)
                        .border_dashed(),
                    "Dashed arc",
                    "Listed in space (non-canonical)",
                ))
                .child(swatch_row(
                    div().size(scaled(6.)).rounded(PILL).bg(t.link),
                    "Corner dot",
                    "Room seen by 2+ accounts",
                ))
        });

        div()
            .absolute()
            .bottom(scaled(10.))
            .left(scaled(10.))
            .occlude()
            .flex()
            .flex_col()
            .items_start()
            .gap(scaled(6.))
            .children(card)
            .child(toggle)
    }

    /// Unified floating zoom pill bar with hairline separators (`- | 100% | + | Fit`).
    fn render_network_hud_zoom(&self, p: u64, base: &str) -> Div {
        let t = &self.tokens;
        let zoom_pct = self.network_map.camera.zoom_pct();
        let sep = || {
            div()
                .h(scaled(14.))
                .border_l(OUTLINE)
                .border_color(t.divider)
        };

        div()
            .absolute()
            .bottom(scaled(10.))
            .right(scaled(10.))
            .occlude()
            .px(scaled(2.))
            .py(spaced(2.))
            .rounded(RADIUS_OVERLAY)
            .bg(t.overlay.opacity(if t.high_contrast { 0.98 } else { 0.92 }))
            .border(OUTLINE)
            .border_color(t.divider)
            .floats()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(1.))
            .child(
                self.nm_pill_item(
                    p,
                    format!("{base}.zoom.out"),
                    "Zoom out".to_owned(),
                    Box::new(ZoomOut),
                )
                .child(icon(Icon::Minus, 12.).text_color(t.text)),
            )
            .child(sep())
            .child(
                self.nm_pill_item(
                    p,
                    format!("{base}.zoom.fit"),
                    format!("Fit graph to view ({zoom_pct}%)"),
                    Box::new(Fit),
                )
                .px(scaled(7.))
                .font_family(fonts::code())
                .text_size(scaled(11.))
                .text_color(t.text_muted)
                .child(format!("{zoom_pct}%")),
            )
            .child(sep())
            .child(
                self.nm_pill_item(
                    p,
                    format!("{base}.zoom.in"),
                    "Zoom in".to_owned(),
                    Box::new(ZoomIn),
                )
                .child(icon(Icon::Plus, 12.).text_color(t.text)),
            )
            .child(sep())
            .child(
                self.nm_pill_item(
                    p,
                    format!("{base}.fit"),
                    "Fit all nodes in view".to_owned(),
                    Box::new(Fit),
                )
                .child(icon(Icon::Crosshair, 12.).text_color(t.text_muted)),
            )
    }

    fn render_network_inspector(&self, p: u64, base: &str) -> AnyElement {
        let t = &self.tokens;
        let nm = &self.network_map;

        let selected_node = nm.selected.and_then(|sel| {
            nm.graph
                .nodes
                .iter()
                .find(|n| n.kind == sel.kind && n.id == sel.id)
        });

        let content: Stateful<Div> = if let Some(node) = selected_node {
            self.render_selected_inspector(p, base, node)
        } else {
            self.render_overview_inspector(p)
        };

        div()
            .id(SharedString::from(format!("network-map-{p}-inspector")))
            .role(Role::Region)
            .aria_label("Network map inspector")
            .flex_none()
            .w(scaled(INSPECTOR_WIDTH))
            .h_full()
            .bg(t.background)
            .border_l(OUTLINE)
            .border_color(t.divider)
            .flex()
            .flex_col()
            .min_h_0()
            .child(scrolled(
                format!("network-map-{p}-inspector-scroll"),
                div().flex_1().min_h_0(),
                content,
            ))
            .into_any_element()
    }

    fn render_overview_inspector(&self, p: u64) -> Stateful<Div> {
        let t = &self.tokens;
        let snap = self.network_map_snap();
        let observed = self.network_map.observed_people;
        let people_val = if snap.show_people && observed > snap.people {
            format!("{} / {observed} (capped)", snap.people)
        } else {
            snap.people.to_string()
        };
        div()
            .id(SharedString::from(format!("network-map-{p}-overview")))
            .p(scaled(12.))
            .flex()
            .flex_col()
            .gap(scaled(10.))
            .child(
                div()
                    .text_size(scaled(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text)
                    .child("Profile network"),
            )
            .child(
                div()
                    .text_size(scaled(12.))
                    .text_color(t.text_muted)
                    .child("Built from locally synced rooms, spaces, cached members, and your local message index. Zero network requests unless you fetch missing member lists."),
            )
            .child(self.inspector_kv("Accounts", &snap.accounts.to_string()))
            .child(self.inspector_kv("Spaces", &snap.spaces.to_string()))
            .child(self.inspector_kv("Rooms", &snap.rooms.to_string()))
            .child(self.inspector_kv(
                "Full member lists",
                &format!("{} / {}", snap.members_synced_rooms, snap.members_total_rooms),
            ))
            .child(self.inspector_kv("Active people", &people_val))
            .child(self.inspector_kv("Canonical links", &snap.canonical_edges.to_string()))
            .child(self.inspector_kv("Listed links", &snap.listed_edges.to_string()))
            .child(
                div()
                    .pt(spaced(6.))
                    .border_t(OUTLINE)
                    .border_color(t.divider)
                    .text_size(scaled(11.5))
                    .text_color(t.text_muted)
                    .child("Click a node or press n / p to inspect it. Drag any node to pin it; press , for Display & Forces."),
            )
    }

    fn render_selected_inspector(&self, p: u64, base: &str, node: &GraphNode) -> Stateful<Div> {
        let t = &self.tokens;
        let nm = &self.network_map;
        let nr = NodeRef {
            kind: node.kind,
            id: node.id,
        };
        let hue = t.hashed(self.node_colour_seed(nr));
        let drawn_label = self.node_label_for(nr, Reader::Eye);
        let pinned = nm.sim.is_pinned(nr);
        let kind_word = match node.kind {
            NodeKind::Account => "Profile account",
            NodeKind::Space => "Space",
            NodeKind::Room => {
                if nm.room_meta.get(&node.id).is_some_and(|m| m.is_direct) {
                    "Direct message"
                } else {
                    "Room"
                }
            }
            NodeKind::Person => "Person",
        };

        let header = div()
            .flex()
            .flex_row()
            .items_start()
            .justify_between()
            .gap(scaled(8.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(scaled(2.))
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(scaled(6.))
                            .child(
                                div()
                                    .flex_none()
                                    .size(scaled(10.))
                                    .rounded(px(match node.kind {
                                        NodeKind::Person => 99.0,
                                        _ => 3.0,
                                    }))
                                    .bg(hue),
                            )
                            .child(
                                div()
                                    .text_size(scaled(13.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text)
                                    .truncate()
                                    .child(crate::emoji::text(drawn_label)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(scaled(11.))
                            .text_color(t.text_muted)
                            .child(kind_word),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(4.))
                    .child(
                        self.nm_toolbar_button(
                            p,
                            format!("{base}.inspector.pin"),
                            if pinned {
                                "Unpin node".to_owned()
                            } else {
                                "Pin node in place".to_owned()
                            },
                            pinned,
                            Box::new(TogglePin),
                        )
                        .child(
                            icon(if pinned { Icon::Unpin } else { Icon::Pin }, 12.)
                                .text_color(if pinned { t.text } else { t.text_muted }),
                        )
                        .child(if pinned { "Pinned" } else { "Pin" }),
                    )
                    .child(
                        self.nm_toolbar_button(
                            p,
                            format!("{base}.inspector.clear"),
                            "Clear node selection".to_owned(),
                            false,
                            Box::new(ClearSelection),
                        )
                        .child("×"),
                    ),
            );

        let members_synced_row = matches!(node.kind, NodeKind::Room | NodeKind::Space).then(|| {
            let synced = self.network_room_members_synced(node.id);
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(scaled(6.))
                .child(self.inspector_kv(
                    "Member list",
                    if synced {
                        "Full (local)"
                    } else {
                        "Lazy-loaded"
                    },
                ))
                .when(!synced && !nm.syncing_members, |d| {
                    d.child(
                        self.nm_toolbar_button(
                            p,
                            format!("{base}.inspector.sync_members"),
                            "Fetch full member lists for unsynced rooms".to_owned(),
                            false,
                            Box::new(SyncMembers),
                        )
                        .child("Fetch"),
                    )
                })
        });

        let metrics = match node.kind {
            NodeKind::Room | NodeKind::Space => Some(
                div()
                    .flex()
                    .flex_col()
                    .gap(scaled(6.))
                    .child(self.inspector_meter(
                        "Members",
                        &node.members.to_string(),
                        f32::from(node.member_score) / 1000.0,
                        hue,
                    ))
                    .child(self.inspector_meter(
                        "Activity",
                        &format_rate(node.msgs_per_day_tenths),
                        f32::from(node.activity_score) / 1000.0,
                        hue,
                    ))
                    .children(members_synced_row),
            ),
            NodeKind::Person => {
                let rooms_connected = nm
                    .graph
                    .member_edges
                    .iter()
                    .filter(|e| e.member_kind == NodeKind::Person && e.member == node.id)
                    .count();
                Some(
                    div()
                        .flex()
                        .flex_col()
                        .gap(scaled(4.))
                        .child(self.inspector_kv("Connected rooms", &rooms_connected.to_string()))
                        .child(
                            self.inspector_kv(
                                "Messages in window",
                                &node.msgs_in_window.to_string(),
                            ),
                        ),
                )
            }
            NodeKind::Account => {
                let rooms_connected = nm
                    .graph
                    .member_edges
                    .iter()
                    .filter(|e| e.member_kind == NodeKind::Account && e.member == node.id)
                    .count();
                Some(self.inspector_kv("Joined rooms", &rooms_connected.to_string()))
            }
        };

        // Multi-account open chooser when 2+ profile accounts observe this room (D11 / NM-10).
        let chooser = nm
            .choosing_account
            .as_ref()
            .filter(|(rid, _)| node.kind == NodeKind::Room && *rid == node.id)
            .map(|(_, choices)| {
                let buttons = choices.iter().enumerate().map(|(i, &acct_idx)| {
                    let display = self.account_name(acct_idx, Reader::Eye);
                    self.nm_toolbar_button(
                        p,
                        format!("{base}.choose.{}", acct_idx + 1),
                        format!("Open room as account {}", acct_idx + 1),
                        false,
                        Box::new(OpenSelectedAs {
                            account: acct_idx + 1,
                        }),
                    )
                    .child(format!("{}.", i + 1))
                    .child(self.account_face(acct_idx, 13.))
                    .child(crate::emoji::text(display))
                });
                div()
                    .id(SharedString::from(format!("network-map-{p}-chooser")))
                    .role(Role::Region)
                    .aria_label("Choose which account opens this room")
                    .p(scaled(9.))
                    .rounded(RADIUS_CONTROL)
                    .bg(t.surface_raised)
                    .border(OUTLINE)
                    .border_color(t.link)
                    .flex()
                    .flex_col()
                    .gap(scaled(6.))
                    .child(
                        div()
                            .text_size(scaled(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text)
                            .child("Open room as which account?"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(scaled(4.))
                            .children(buttons),
                    )
                    .child(
                        self.nm_toolbar_button(
                            p,
                            format!("{base}.choose.cancel"),
                            "Cancel account chooser".to_owned(),
                            false,
                            Box::new(CancelChooseAccount),
                        )
                        .child("Cancel"),
                    )
            });

        let open_action = (node.kind == NodeKind::Room && chooser.is_none()).then(|| {
            self.nm_toolbar_button(
                p,
                format!("{base}.inspector.open"),
                "Open selected room".to_owned(),
                true,
                Box::new(OpenSelected),
            )
            .justify_center()
            .child("Open room")
        });

        // Accounts observing this node.
        let seen_by = (!node.seen_by.is_empty()).then(|| {
            let chips = node.seen_by.iter().map(|&a| {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "seen_by holds 0-based active account indices"
                )]
                let idx = a as usize;
                if node.kind == NodeKind::Account {
                    return div()
                        .px(scaled(6.))
                        .py(spaced(2.))
                        .rounded(RADIUS_CONTROL)
                        .bg(t.surface_raised)
                        .text_size(scaled(11.))
                        .text_color(t.text)
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(scaled(4.))
                        .child(self.account_face(idx, 12.))
                        .child(crate::emoji::text(self.account_name(idx, Reader::Eye)))
                        .into_any_element();
                }
                let action: Box<dyn Action> = if node.kind == NodeKind::Room {
                    Box::new(OpenSelectedAs { account: idx + 1 })
                } else {
                    Box::new(SelectNode {
                        kind: NodeKindArg::Account,
                        id: a,
                    })
                };
                self.nm_toolbar_button(
                    p,
                    format!("{base}.inspector.seen_by.{}", idx + 1),
                    format!("Account {}", idx + 1),
                    false,
                    action,
                )
                .child(self.account_face(idx, 12.))
                .child(crate::emoji::text(self.account_name(idx, Reader::Eye)))
                .into_any_element()
            });
            div()
                .flex()
                .flex_col()
                .gap(scaled(4.))
                .child(self.inspector_section_title("Seen by"))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(scaled(4.))
                        .children(chips),
                )
        });

        // Parent spaces (canonical vs. listed).
        let parents: Vec<(u64, SpaceEdgeKind)> =
            if matches!(node.kind, NodeKind::Room | NodeKind::Space) {
                nm.graph
                    .space_edges
                    .iter()
                    .filter(|e| e.child == node.id)
                    .map(|e| (e.parent, e.kind))
                    .collect()
            } else {
                Vec::new()
            };
        let parents_section = (!parents.is_empty()).then(|| {
            let rows = parents.iter().enumerate().map(|(i, &(sp_id, kind))| {
                let target = NodeRef {
                    kind: NodeKind::Space,
                    id: sp_id,
                };
                let badge = if kind == SpaceEdgeKind::Canonical {
                    "canonical"
                } else {
                    "listed"
                };
                self.inspector_link_row(
                    p,
                    format!("{base}.inspector.parent.{i}"),
                    target,
                    badge,
                    kind == SpaceEdgeKind::Canonical,
                )
            });
            div()
                .flex()
                .flex_col()
                .gap(scaled(3.))
                .child(self.inspector_section_title("Spaces"))
                .children(rows)
        });

        // Child rooms/subspaces for a Space.
        let children: Vec<(NodeRef, SpaceEdgeKind)> = if node.kind == NodeKind::Space {
            nm.graph
                .space_edges
                .iter()
                .filter(|e| e.parent == node.id)
                .map(|e| {
                    (
                        NodeRef {
                            kind: nm.room_kind(e.child),
                            id: e.child,
                        },
                        e.kind,
                    )
                })
                .collect()
        } else {
            Vec::new()
        };
        let children_section = (!children.is_empty()).then(|| {
            let rows = children
                .iter()
                .take(18)
                .enumerate()
                .map(|(i, &(child, kind))| {
                    let badge = if kind == SpaceEdgeKind::Canonical {
                        "canonical"
                    } else {
                        "listed"
                    };
                    self.inspector_link_row(
                        p,
                        format!("{base}.inspector.child.{i}"),
                        child,
                        badge,
                        kind == SpaceEdgeKind::Canonical,
                    )
                });
            div()
                .flex()
                .flex_col()
                .gap(scaled(3.))
                .child(self.inspector_section_title("Contains"))
                .children(rows)
        });

        // Connected people (for rooms) or connected rooms (for people/accounts).
        let connected_section = match node.kind {
            NodeKind::Room => {
                let people: Vec<NodeRef> = nm
                    .graph
                    .member_edges
                    .iter()
                    .filter(|e| e.room == node.id && e.member_kind == NodeKind::Person)
                    .map(|e| NodeRef {
                        kind: NodeKind::Person,
                        id: e.member,
                    })
                    .take(14)
                    .collect();
                (!people.is_empty()).then(|| {
                    let rows = people.iter().enumerate().map(|(i, &person)| {
                        self.inspector_link_row(
                            p,
                            format!("{base}.inspector.person.{i}"),
                            person,
                            "member",
                            false,
                        )
                    });
                    div()
                        .flex()
                        .flex_col()
                        .gap(scaled(3.))
                        .child(self.inspector_section_title("Active people"))
                        .children(rows)
                })
            }
            NodeKind::Person | NodeKind::Account => {
                let rooms: Vec<NodeRef> = nm
                    .graph
                    .member_edges
                    .iter()
                    .filter(|e| e.member_kind == node.kind && e.member == node.id)
                    .map(|e| NodeRef {
                        kind: nm.room_kind(e.room),
                        id: e.room,
                    })
                    .take(16)
                    .collect();
                (!rooms.is_empty()).then(|| {
                    let rows = rooms.iter().enumerate().map(|(i, &room)| {
                        let badge = if room.kind == NodeKind::Space {
                            "space"
                        } else {
                            "room"
                        };
                        self.inspector_link_row(
                            p,
                            format!("{base}.inspector.room.{i}"),
                            room,
                            badge,
                            false,
                        )
                    });
                    div()
                        .flex()
                        .flex_col()
                        .gap(scaled(3.))
                        .child(self.inspector_section_title("Connected rooms"))
                        .children(rows)
                })
            }
            NodeKind::Space => None,
        };

        div()
            .id(SharedString::from(format!("network-map-{p}-selected")))
            .p(scaled(12.))
            .flex()
            .flex_col()
            .gap(scaled(10.))
            .child(header)
            .children(metrics)
            .children(chooser)
            .children(open_action)
            .children(seen_by)
            .children(parents_section)
            .children(children_section)
            .children(connected_section)
    }

    fn controls_section_title(&self, title: &'static str) -> Div {
        div()
            .text_size(scaled(10.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.tokens.text_muted)
            .child(title)
    }

    fn inspector_section_title(&self, title: &'static str) -> Div {
        div()
            .pt(spaced(4.))
            .text_size(scaled(10.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.tokens.text_muted)
            .child(title)
    }

    fn inspector_kv(&self, label: &'static str, value: &str) -> Div {
        let t = &self.tokens;
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .text_size(scaled(12.))
            .child(div().text_color(t.text_muted).child(label))
            .child(
                div()
                    .font_family(fonts::code())
                    .text_color(t.text)
                    .child(value.to_owned()),
            )
    }

    fn inspector_meter(&self, label: &'static str, value: &str, fill_frac: f32, hue: Hsla) -> Div {
        let t = &self.tokens;
        div()
            .flex()
            .flex_col()
            .gap(scaled(3.))
            .child(self.inspector_kv(label, value))
            .child(
                div()
                    .w_full()
                    .h(scaled(5.))
                    .rounded(RADIUS_SMALL)
                    .bg(t.surface_raised)
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(gpui::relative(fill_frac))
                            .rounded(RADIUS_SMALL)
                            .bg(hue),
                    ),
            )
    }

    fn inspector_link_row(
        &self,
        p: u64,
        accessibility_id: String,
        target: NodeRef,
        badge: &'static str,
        strong_badge: bool,
    ) -> Stateful<Div> {
        let t = &self.tokens;
        let hue = t.hashed(self.node_colour_seed(target));
        let drawn = self.node_label_for(target, Reader::Eye);
        let a11y_label = format!("Select {} ({badge})", node_kind_name(target.kind));
        let action: Box<dyn Action> = Box::new(SelectNode {
            kind: NodeKindArg::from_core(target.kind),
            id: target.id,
        });
        div()
            .id(SharedString::from(accessibility_id.clone()))
            .role(Role::Button)
            .aria_label(a11y_label)
            .pressable(accessibility_id, click_all(p, vec![action]))
            .cursor_pointer()
            .px(scaled(7.))
            .py(spaced(4.))
            .rounded(RADIUS_SMALL)
            .bg(t.surface)
            .hover(|d| d.bg(t.hover))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(scaled(6.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(6.))
                    .min_w_0()
                    .child(
                        div()
                            .flex_none()
                            .size(scaled(7.))
                            .rounded(px(match target.kind {
                                NodeKind::Person => 99.0,
                                _ => 2.0,
                            }))
                            .bg(hue),
                    )
                    .child(
                        div()
                            .text_size(scaled(11.5))
                            .text_color(t.text)
                            .truncate()
                            .child(crate::emoji::text(drawn)),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .font_family(fonts::code())
                    .text_size(scaled(10.))
                    .text_color(if strong_badge { t.text } else { t.text_muted })
                    .child(badge),
            )
    }

    /// Sunken track holding mutually-exclusive segmented options.
    fn nm_segment_track(&self) -> Div {
        let t = &self.tokens;
        div()
            .p(scaled(2.))
            .rounded(RADIUS_CONTROL)
            .bg(t.surface_raised)
            .border(OUTLINE)
            .border_color(t.divider)
            .sinks_in()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(2.))
    }

    /// One option inside a segmented track.
    fn nm_segment(
        &self,
        p: u64,
        accessibility_id: String,
        aria_label: String,
        active: bool,
        action: Box<dyn Action>,
    ) -> Stateful<Div> {
        let t = &self.tokens;
        div()
            .id(SharedString::from(accessibility_id.clone()))
            .role(Role::Button)
            .aria_label(aria_label)
            .aria_toggled(active.into())
            .pressable(accessibility_id, click_all(p, vec![action]))
            .cursor_pointer()
            .px(scaled(8.))
            .py(spaced(3.))
            .rounded(RADIUS_SMALL)
            .when(active, |d| {
                d.bg(t.surface)
                    .border(OUTLINE)
                    .border_color(t.divider)
                    .stands_out(false)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.text)
            })
            .when(!active, |d| {
                d.text_color(t.text_muted).hover(|h| h.bg(t.hover))
            })
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(4.))
            .text_size(scaled(11.5))
    }

    /// Calm bordered action button for the header bar and popover footer.
    fn nm_toolbar_button(
        &self,
        p: u64,
        accessibility_id: String,
        aria_label: String,
        active: bool,
        action: Box<dyn Action>,
    ) -> Stateful<Div> {
        let t = &self.tokens;
        div()
            .id(SharedString::from(accessibility_id.clone()))
            .role(Role::Button)
            .aria_label(aria_label)
            .aria_toggled(active.into())
            .pressable(accessibility_id, click_all(p, vec![action]))
            .cursor_pointer()
            .flex_none()
            .px(scaled(8.))
            .py(spaced(4.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(if active { t.link } else { t.divider })
            .bg(if active { t.selection } else { t.surface })
            .stands_out(active)
            .hover(|d| d.bg(t.hover))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(5.))
            .text_size(scaled(11.5))
            .text_color(if active { t.text } else { t.text_muted })
    }

    /// Minimal borderless button inside a unified floating pill bar.
    fn nm_pill_item(
        &self,
        p: u64,
        accessibility_id: String,
        aria_label: String,
        action: Box<dyn Action>,
    ) -> Stateful<Div> {
        let t = &self.tokens;
        div()
            .id(SharedString::from(accessibility_id.clone()))
            .role(Role::Button)
            .aria_label(aria_label)
            .pressable(accessibility_id, click_all(p, vec![action]))
            .cursor_pointer()
            .px(scaled(6.))
            .py(spaced(4.))
            .rounded(RADIUS_SMALL)
            .hover(|d| d.bg(t.hover))
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
    }

    /// Small square icon button for steppers and inline actions.
    fn nm_icon_pill(
        &self,
        p: u64,
        accessibility_id: String,
        aria_label: String,
        action: Box<dyn Action>,
    ) -> Stateful<Div> {
        let t = &self.tokens;
        div()
            .id(SharedString::from(accessibility_id.clone()))
            .role(Role::Button)
            .aria_label(aria_label)
            .pressable(accessibility_id, click_all(p, vec![action]))
            .cursor_pointer()
            .size(scaled(22.))
            .rounded(RADIUS_SMALL)
            .bg(t.surface_raised)
            .border(OUTLINE)
            .border_color(t.divider)
            .hover(|d| d.bg(t.hover))
            .flex()
            .items_center()
            .justify_center()
    }

    /// Tactile pill switch row (`label` on left, switch track + thumb on right).
    fn nm_switch_row(
        &self,
        p: u64,
        accessibility_id: String,
        label: &'static str,
        on: bool,
        action: Box<dyn Action>,
    ) -> Stateful<Div> {
        let t = &self.tokens;
        let track = div()
            .w(scaled(30.))
            .h(scaled(16.))
            .p(scaled(2.))
            .rounded(PILL)
            .bg(if on { t.link } else { t.surface_raised })
            .border(OUTLINE)
            .border_color(if on { t.link } else { t.divider })
            .flex()
            .flex_row()
            .items_center()
            .when(on, gpui::Styled::justify_end)
            .when(!on, gpui::Styled::justify_start)
            .child(div().size(scaled(10.)).rounded(PILL).bg(if on {
                t.surface
            } else {
                t.text_muted
            }));
        div()
            .id(SharedString::from(accessibility_id.clone()))
            .role(Role::CheckBox)
            .aria_label(label)
            .aria_toggled(on.into())
            .pressable(accessibility_id, click_all(p, vec![action]))
            .cursor_pointer()
            .px(scaled(4.))
            .py(spaced(2.))
            .rounded(RADIUS_SMALL)
            .hover(|d| d.bg(t.hover))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(scaled(8.))
            .child(div().text_size(scaled(12.)).text_color(t.text).child(label))
            .child(track)
    }

    /// Visual force gauge row with `−` / gauge bar / `+` controls.
    fn nm_force_row(
        &self,
        p: u64,
        base_id: &str,
        label: &'static str,
        readout: String,
        frac: f32,
        param: ForceParamArg,
    ) -> Div {
        let t = &self.tokens;
        div()
            .flex()
            .flex_col()
            .gap(scaled(4.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .text_size(scaled(11.5))
                    .child(div().text_color(t.text).child(label))
                    .child(
                        div()
                            .font_family(fonts::code())
                            .text_size(scaled(10.5))
                            .text_color(t.text_muted)
                            .child(readout),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(6.))
                    .child(
                        self.nm_icon_pill(
                            p,
                            format!("{base_id}.dec"),
                            format!("Decrease {label}"),
                            Box::new(AdjustForce { param, delta: -1 }),
                        )
                        .child(icon(Icon::Minus, 11.).text_color(t.text)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .h(scaled(6.))
                            .rounded(PILL)
                            .bg(t.surface_raised)
                            .border(OUTLINE)
                            .border_color(t.divider)
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui::relative(frac))
                                    .rounded(PILL)
                                    .bg(t.link),
                            ),
                    )
                    .child(
                        self.nm_icon_pill(
                            p,
                            format!("{base_id}.inc"),
                            format!("Increase {label}"),
                            Box::new(AdjustForce { param, delta: 1 }),
                        )
                        .child(icon(Icon::Plus, 11.).text_color(t.text)),
                    ),
            )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "renders one people-cap stepper row with decrease, increase, and max actions"
    )]
    fn nm_cap_stepper(
        &self,
        p: u64,
        base_id: &str,
        label: &'static str,
        value: usize,
        max_val: usize,
        dec: Box<dyn Action>,
        inc: Box<dyn Action>,
        max_action: Box<dyn Action>,
    ) -> Div {
        let t = &self.tokens;
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(scaled(6.))
            .child(
                div()
                    .text_size(scaled(11.5))
                    .text_color(t.text)
                    .child(label),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(4.))
                    .child(
                        self.nm_icon_pill(
                            p,
                            format!("{base_id}.dec"),
                            format!("Decrease {label} limit"),
                            dec,
                        )
                        .child(icon(Icon::Minus, 11.).text_color(t.text)),
                    )
                    .child(
                        div()
                            .w(scaled(46.))
                            .text_center()
                            .font_family(fonts::code())
                            .text_size(scaled(11.))
                            .text_color(t.text)
                            .child(value.to_string()),
                    )
                    .child(
                        self.nm_icon_pill(
                            p,
                            format!("{base_id}.inc"),
                            format!("Increase {label} limit"),
                            inc,
                        )
                        .child(icon(Icon::Plus, 11.).text_color(t.text)),
                    )
                    .when(value < max_val, |d| {
                        d.child(
                            self.nm_toolbar_button(
                                p,
                                format!("{base_id}.max"),
                                format!("Set {label} limit to maximum ({max_val})"),
                                false,
                                max_action,
                            )
                            .px(scaled(6.))
                            .py(spaced(2.))
                            .child("Max"),
                        )
                    }),
            )
    }
}
