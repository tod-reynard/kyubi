// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Layout chrome, toolbar, canvas HUD, collapsible legend, right-hand node
//! inspector, and window-bar button for the 2D profile network map
//! ([D1070](../../../../docs/architecture.md#decision-records);
//! [plans/network-map.md](../../../../docs/plans/network-map.md)).
//!
//! Every control carries a stable ID, role, `aria_label` and `accessibility_id`
//! with zero Matrix identifiers (D25, D92), and every click dispatches a named
//! `network_map::*` action (D200).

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
    BurstSignals, CancelChooseAccount, CancelSyncMembers, ClearSelection, CycleLabels, Fit,
    NodeKindArg, OpenSelected, OpenSelectedAs, Reseed, SelectNode, SetAccountFilter, SetSizeMode,
    SetWindow, SizeModeArg, SyncMembers, Toggle, ToggleHierarchy, ToggleHulls, ToggleInspector,
    ToggleLegend, TogglePeople, TogglePin, ToggleSignals, WindowArg, ZoomIn, ZoomOut,
};
use super::{format_rate, label_mode_name, node_kind_name};
use crate::a11y::Pressable as _;
use crate::accounts::Reader;
use crate::assets::Icon;
use crate::scroll::scrolled;
use crate::theme::{OUTLINE, RADIUS_CONTROL, RADIUS_SMALL, fonts, scaled, spaced};
use crate::workspace::Workspace;
use crate::workspace::identity::Element;
use crate::workspace::timeline_view::click_all;

/// Width of the right-hand node inspector sidebar, in design pixels.
const INSPECTOR_WIDTH: f32 = 276.0;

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

    /// Renders the `ViewKind::NetworkMap` panel body (toolbar + canvas + HUD + inspector).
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
                        .rounded(RADIUS_CONTROL)
                        .bg(t.overlay)
                        .border(OUTLINE)
                        .border_color(t.divider)
                        .text_size(scaled(12.5))
                        .text_color(t.text_muted)
                        .child(msg),
                )
        });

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

    fn render_network_toolbar(&self, p: u64, base: &str) -> Div {
        let t = &self.tokens;
        let nm = &self.network_map;
        let live = self.live_accounts();

        let accounts_row = (live.len() > 1).then(|| {
            let all = self
                .nm_chip(
                    p,
                    format!("{base}.account.all"),
                    "All accounts".to_owned(),
                    nm.account_filter.is_none(),
                    Box::new(SetAccountFilter { account: None }),
                )
                .role(Role::Tab)
                .child("All accounts");
            let each = live.iter().map(|&idx| {
                self.nm_chip(
                    p,
                    format!("{base}.account.{}", idx + 1),
                    self.account_name(idx, Reader::Tree),
                    nm.account_filter == Some(idx),
                    Box::new(SetAccountFilter {
                        account: Some(idx + 1),
                    }),
                )
                .role(Role::Tab)
                .child(self.account_avatar(idx, 13., Element::TabAccountAvatar))
                .child(crate::emoji::text(self.account_name(idx, Reader::Eye)))
            });
            div()
                .id(SharedString::from(format!("network-map-{p}-accounts")))
                .role(Role::TabList)
                .aria_label("Filter network map by account")
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(scaled(2.))
                .child(all)
                .children(each)
        });

        let size_modes = [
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
            self.nm_chip(
                p,
                format!("{base}.size.{slug}"),
                format!("Size rooms by {title}"),
                nm.size_mode == mode,
                Box::new(SetSizeMode { mode: arg }),
            )
            .child(title)
        });

        let windows = [
            (ActivityWindow::Hours24, WindowArg::Hours24, "24h"),
            (ActivityWindow::Days7, WindowArg::Days7, "7d"),
            (ActivityWindow::Days30, WindowArg::Days30, "30d"),
            (ActivityWindow::All, WindowArg::All, "All"),
        ]
        .map(|(win, arg, label)| {
            self.nm_chip(
                p,
                format!("{base}.window.{}", label.to_lowercase()),
                format!("Activity window {label}"),
                nm.window == win,
                Box::new(SetWindow { window: arg }),
            )
            .child(label)
        });

        let labels_text = format!("Labels: {}", label_mode_name(nm.labels));
        let signals_text = if nm.reduced_motion {
            "Signals: Reduced motion"
        } else if nm.live_signals {
            "Signals: Live"
        } else {
            "Signals: Paused"
        };
        let snap = self.network_map_snap();
        let unsynced_members = snap
            .members_total_rooms
            .saturating_sub(snap.members_synced_rooms);
        let sync_members_chip = if nm.syncing_members {
            Some(
                self.nm_chip(
                    p,
                    format!("{base}.sync_members"),
                    "Cancel fetching missing member lists".to_owned(),
                    true,
                    Box::new(CancelSyncMembers),
                )
                .child(format!(
                    "Fetching {}/{} · Cancel",
                    nm.sync_members_done,
                    nm.sync_members_total.max(1)
                )),
            )
        } else if unsynced_members > 0 {
            Some(
                self.nm_chip(
                    p,
                    format!("{base}.sync_members"),
                    format!("Fetch full member lists for {unsynced_members} rooms"),
                    false,
                    Box::new(SyncMembers),
                )
                .child(format!("Fetch members ({unsynced_members})")),
            )
        } else {
            None
        };

        let layers = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(3.))
            .child(
                self.nm_chip(
                    p,
                    format!("{base}.layer.hierarchy"),
                    "Toggle space hierarchy arcs".to_owned(),
                    nm.show_hierarchy,
                    Box::new(ToggleHierarchy),
                )
                .child("Hierarchy"),
            )
            .child(
                self.nm_chip(
                    p,
                    format!("{base}.layer.hulls"),
                    "Toggle canonical space hulls".to_owned(),
                    nm.show_hulls,
                    Box::new(ToggleHulls),
                )
                .child("Hulls"),
            )
            .child(
                self.nm_chip(
                    p,
                    format!("{base}.layer.people"),
                    "Toggle locally observed people".to_owned(),
                    nm.show_people,
                    Box::new(TogglePeople),
                )
                .child("People"),
            )
            .child(
                self.nm_chip(
                    p,
                    format!("{base}.layer.labels"),
                    labels_text.clone(),
                    nm.labels != LabelMode::None,
                    Box::new(CycleLabels),
                )
                .child(labels_text),
            )
            .child(
                self.nm_chip(
                    p,
                    format!("{base}.layer.signals"),
                    signals_text.to_owned(),
                    nm.live_signals && !nm.reduced_motion,
                    Box::new(ToggleSignals),
                )
                .child(signals_text),
            )
            .when(!nm.reduced_motion, |d| {
                d.child(
                    self.nm_chip(
                        p,
                        format!("{base}.layer.burst"),
                        "Burst sample message signals".to_owned(),
                        false,
                        Box::new(BurstSignals),
                    )
                    .child("Burst"),
                )
            })
            .children(sync_members_chip);

        div()
            .flex_none()
            .px(scaled(10.))
            .py(spaced(6.))
            .flex()
            .flex_col()
            .gap(scaled(5.))
            .bg(t.background)
            .border_b(OUTLINE)
            .border_color(t.divider)
            .children(accounts_row)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(scaled(8.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(scaled(2.))
                            .children(size_modes),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(scaled(2.))
                            .children(windows),
                    )
                    .child(layers),
            )
    }

    fn render_network_hud_stats(&self, p: u64) -> Stateful<Div> {
        let t = &self.tokens;
        let snap = self.network_map_snap();
        let summary = format!(
            "{} spaces · {} rooms · {} people · {} canonical / {} listed",
            snap.spaces, snap.rooms, snap.people, snap.canonical_edges, snap.listed_edges
        );
        div()
            .id(SharedString::from(format!("network-map-{p}-stats")))
            .role(Role::Status)
            .aria_label(summary.clone())
            .absolute()
            .top(scaled(10.))
            .left(scaled(10.))
            .px(scaled(9.))
            .py(spaced(4.))
            .rounded(RADIUS_CONTROL)
            .bg(t.overlay.opacity(if t.high_contrast { 0.98 } else { 0.9 }))
            .border(OUTLINE)
            .border_color(t.divider)
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .text_size(scaled(11.))
            .font_family(fonts::code())
            .text_color(t.text_muted)
            .child(summary)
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
            .when(snap.syncing_members, |d| {
                d.child(
                    div()
                        .px(scaled(5.))
                        .py(spaced(1.))
                        .rounded(RADIUS_SMALL)
                        .bg(t.selection)
                        .text_size(scaled(10.))
                        .text_color(t.text)
                        .child("fetching members…"),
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
            .nm_chip(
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
            .child(if open { "Legend ▾" } else { "Legend ▸" });

        let card = open.then(|| {
            let row = |tag: &'static str, desc: &'static str| {
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(6.))
                    .text_size(scaled(11.))
                    .child(
                        div()
                            .font_family(fonts::code())
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text)
                            .child(tag),
                    )
                    .child(div().text_color(t.text_muted).child(desc))
            };
            div()
                .id(SharedString::from(format!("network-map-{p}-legend-card")))
                .p(scaled(10.))
                .rounded(RADIUS_CONTROL)
                .bg(t.overlay.opacity(if t.high_contrast { 0.98 } else { 0.94 }))
                .border(OUTLINE)
                .border_color(t.divider)
                .flex()
                .flex_col()
                .gap(scaled(4.))
                .child(row("Hexagon", "Matrix space (double-framed)"))
                .child(row(
                    "Square",
                    "Room — outer = members, core & halo = msgs/day",
                ))
                .child(row("Circle", "Locally observed person"))
                .child(row("Framed chip", "Your profile account (dashed = paused)"))
                .child(row("Solid arc", "Canonical parent space (bounds hull)"))
                .child(row("Dashed arc", "Also listed in space (non-canonical)"))
                .child(row(
                    "Corner dot",
                    "Room seen by 2+ accounts in this profile",
                ))
        });

        div()
            .absolute()
            .bottom(scaled(10.))
            .left(scaled(10.))
            .flex()
            .flex_col()
            .items_start()
            .gap(scaled(5.))
            .children(card)
            .child(toggle)
    }

    fn render_network_hud_zoom(&self, p: u64, base: &str) -> Div {
        let t = &self.tokens;
        let zoom_pct = self.network_map.camera.zoom_pct();
        let inspector_open = self.network_map.inspector_open;
        div()
            .absolute()
            .bottom(scaled(10.))
            .right(scaled(10.))
            .p(scaled(3.))
            .rounded(RADIUS_CONTROL)
            .bg(t.overlay.opacity(if t.high_contrast { 0.98 } else { 0.92 }))
            .border(OUTLINE)
            .border_color(t.divider)
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(2.))
            .child(
                self.nm_chip(
                    p,
                    format!("{base}.zoom.out"),
                    "Zoom out".to_owned(),
                    false,
                    Box::new(ZoomOut),
                )
                .child("−"),
            )
            .child(
                self.nm_chip(
                    p,
                    format!("{base}.zoom.fit"),
                    format!("Fit graph to view ({zoom_pct}%)"),
                    false,
                    Box::new(Fit),
                )
                .font_family(fonts::code())
                .child(format!("{zoom_pct}%")),
            )
            .child(
                self.nm_chip(
                    p,
                    format!("{base}.zoom.in"),
                    "Zoom in".to_owned(),
                    false,
                    Box::new(ZoomIn),
                )
                .child("+"),
            )
            .child(
                self.nm_chip(
                    p,
                    format!("{base}.reseed"),
                    "Re-settle layout".to_owned(),
                    false,
                    Box::new(Reseed),
                )
                .child("Reseed"),
            )
            .child(
                self.nm_chip(
                    p,
                    format!("{base}.inspector.toggle"),
                    if inspector_open {
                        "Hide inspector".to_owned()
                    } else {
                        "Show inspector".to_owned()
                    },
                    inspector_open,
                    Box::new(ToggleInspector),
                )
                .child("Inspector"),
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
            .child(self.inspector_kv("Active people", &snap.people.to_string()))
            .child(self.inspector_kv("Canonical links", &snap.canonical_edges.to_string()))
            .child(self.inspector_kv("Listed links", &snap.listed_edges.to_string()))
            .child(
                div()
                    .pt(spaced(6.))
                    .border_t(OUTLINE)
                    .border_color(t.divider)
                    .text_size(scaled(11.5))
                    .text_color(t.text_muted)
                    .child("Click a node or press n / p to inspect it. Drag any node to pin it in place; double-click a pinned node to release it."),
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
            NodeKind::Room => "Room",
            NodeKind::Person => "Person",
        };

        // Header: swatch + kind + drawn name + Pin + Clear.
        let header = div()
            .flex()
            .flex_col()
            .gap(scaled(6.))
            .child(
                div()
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
                            .child(
                                div()
                                    .size(scaled(10.))
                                    .rounded(px(match node.kind {
                                        NodeKind::Person => 99.0,
                                        _ => 3.0,
                                    }))
                                    .bg(hue),
                            )
                            .child(
                                div()
                                    .text_size(scaled(10.5))
                                    .font_family(fonts::code())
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
                                self.nm_chip(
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
                                .child(if pinned {
                                    "Pinned"
                                } else {
                                    "Pin"
                                }),
                            )
                            .child(
                                self.nm_chip(
                                    p,
                                    format!("{base}.inspector.clear"),
                                    "Clear selection".to_owned(),
                                    false,
                                    Box::new(ClearSelection),
                                )
                                .child("×"),
                            ),
                    ),
            )
            .child(
                div()
                    .text_size(scaled(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text)
                    .child(crate::emoji::text(drawn_label)),
            );

        // Dual metrics (memberships + msgs/day + member-list coverage) for rooms and spaces.
        let metrics = matches!(node.kind, NodeKind::Room | NodeKind::Space).then(|| {
            let rate = format_rate(node.msgs_per_day_tenths);
            let mem_pct = (f32::from(node.member_score) / 1000.0).clamp(0.04, 1.0);
            let act_pct = (f32::from(node.activity_score) / 1000.0).clamp(0.04, 1.0);
            let synced = self.network_room_members_synced(node.id);
            let fetch_chip = (!synced && !nm.syncing_members).then(|| {
                self.nm_chip(
                    p,
                    format!("{base}.inspector.sync_members"),
                    "Fetch missing room member lists".to_owned(),
                    false,
                    Box::new(SyncMembers),
                )
                .child("Fetch missing member lists")
            });
            div()
                .flex()
                .flex_col()
                .gap(scaled(6.))
                .child(self.inspector_meter("Members", &node.members.to_string(), mem_pct, hue))
                .child(self.inspector_meter("Activity", &rate, act_pct, hue))
                .child(
                    self.inspector_kv("Member list", if synced { "full" } else { "lazy-loaded" }),
                )
                .children(fetch_chip)
        });

        // Multi-account open chooser (D11, NM-10) when active for this room.
        let chooser = nm
            .choosing_account
            .as_ref()
            .filter(|(room_id, _)| node.kind == NodeKind::Room && *room_id == node.id)
            .map(|(_, choices)| {
                let btns = choices.iter().map(|&idx| {
                    self.nm_chip(
                        p,
                        format!("{base}.choose.account.{}", idx + 1),
                        format!("Open room as {}", self.account_name(idx, Reader::Tree)),
                        true,
                        Box::new(OpenSelectedAs { account: idx + 1 }),
                    )
                    .child(self.account_avatar(idx, 13., Element::TabAccountAvatar))
                    .child(crate::emoji::text(self.account_name(idx, Reader::Eye)))
                });
                div()
                    .id(SharedString::from(format!("network-map-{p}-chooser")))
                    .role(Role::Group)
                    .aria_label("Choose which account opens this room")
                    .p(scaled(8.))
                    .rounded(RADIUS_CONTROL)
                    .bg(t.surface_raised)
                    .border(OUTLINE)
                    .border_color(t.accent)
                    .flex()
                    .flex_col()
                    .gap(scaled(6.))
                    .child(
                        div()
                            .text_size(scaled(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text)
                            .child("Multiple accounts see this room. Open as:"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(scaled(4.))
                            .children(btns),
                    )
                    .child(
                        self.nm_chip(
                            p,
                            format!("{base}.choose.cancel"),
                            "Cancel choosing account".to_owned(),
                            false,
                            Box::new(CancelChooseAccount),
                        )
                        .child("Cancel"),
                    )
            });

        // Room open action & seen-by chips.
        let open_action = (node.kind == NodeKind::Room && chooser.is_none()).then(|| {
            self.text_button(
                p,
                format!("{base}.inspector.open_room"),
                "Open room",
                true,
                Box::new(OpenSelected),
            )
        });

        let seen_by = (!node.seen_by.is_empty()).then(|| {
            let chips = node.seen_by.iter().map(|&a| {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "seen_by holds 0-based active account indices"
                )]
                let idx = a as usize;
                let allowed_by_filter = nm.account_filter.is_none_or(|f| f == idx);
                if node.kind == NodeKind::Room && !allowed_by_filter {
                    return div()
                        .id(SharedString::from(format!(
                            "network-map-{p}-seen-by-muted-{idx}"
                        )))
                        .px(scaled(7.))
                        .py(spaced(2.))
                        .rounded(RADIUS_CONTROL)
                        .border(OUTLINE)
                        .border_color(t.divider)
                        .bg(t.surface)
                        .text_size(scaled(11.))
                        .text_color(t.text_muted)
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(scaled(4.))
                        .child(self.account_avatar(idx, 12., Element::TabAccountAvatar))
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
                self.nm_chip(
                    p,
                    format!("{base}.inspector.seen_by.{}", idx + 1),
                    format!("Account {}", idx + 1),
                    false,
                    action,
                )
                .child(self.account_avatar(idx, 12., Element::TabAccountAvatar))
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
                            kind: super::paint::room_or_space_kind(&nm.graph.nodes, e.child),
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
                        kind: super::paint::room_or_space_kind(&nm.graph.nodes, e.room),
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

    fn nm_chip(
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
            .px(scaled(7.))
            .py(spaced(3.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(if active { t.link } else { t.divider })
            .bg(if active {
                t.selection
            } else {
                t.surface_raised
            })
            .hover(|d| d.bg(t.hover))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(4.))
            .text_size(scaled(11.5))
            .text_color(if active { t.text } else { t.text_muted })
    }
}
