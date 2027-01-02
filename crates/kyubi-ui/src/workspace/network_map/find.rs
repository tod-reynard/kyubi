// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Finding a node of the network map by its name (D1296): a field over the map
//! with what fits below it. `enter` or a click selects the node and brings it
//! into the middle.
//!
//! How well a name fits is the core's, as in every list that is searched
//! (D551, [`crate::matching`]).

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Div, Entity, FocusHandle, Focusable as _,
    InteractiveElement, IntoElement as _, ParentElement as _, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div,
};
use gpui_base::input::{Input, InputAccessibility, InputEvent, InputState};
use kyubi_core::navigator::Step;
use kyubi_core::network_map::NodeRef;

use super::actions::{FindNode, FoundNext, FoundPrev, LeaveFind, TakeFound};
use super::node_kind_name;
use crate::a11y::Pressable as _;
use crate::accounts::Reader;
use crate::assets::{Icon, icon};
use crate::live_region;
use crate::palette::fold;
use crate::theme::shape::Depth as _;
use crate::theme::{OUTLINE, RADIUS_OVERLAY, RADIUS_SMALL, scaled, spaced};
use crate::workspace::timeline_view::click_all;
use crate::workspace::{Workspace, move_in};

/// How many nodes that fit are listed.
const SHOWN: usize = 8;

/// The search of the map.
#[derive(Default)]
pub(in super::super) struct FindUi {
    /// Made when it is first asked for.
    field: Option<Field>,
    open: bool,
    /// What fits, the best first.
    found: Vec<NodeRef>,
    /// The one that `enter` takes.
    at: usize,
}

struct Field {
    input: Entity<InputState>,
    _heard: Subscription,
}

impl FindUi {
    /// Whether the field is open, and so has the keys.
    pub(super) const fn has_keys(&self) -> bool {
        self.open
    }
}

/// Registers the handlers of the search.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &Context<'_, Workspace>) -> E {
    root.on_action(cx.listener(|this, _: &FindNode, window, cx| this.find_node(window, cx)))
        .on_action(cx.listener(|this, _: &FoundNext, _, cx| this.turn_found(Step::Next, cx)))
        .on_action(cx.listener(|this, _: &FoundPrev, _, cx| this.turn_found(Step::Prev, cx)))
        .on_action(cx.listener(|this, a: &TakeFound, window, cx| {
            this.take_found(a.place, window, cx);
        }))
        .on_action(cx.listener(|this, _: &LeaveFind, window, cx| this.leave_find(window, cx)))
}

impl Workspace {
    /// Opens the field, empty.
    fn find_node(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        // What is typed for a number is taken, as by a click elsewhere.
        self.select_map_number(None, window, cx);
        let input = if let Some(field) = &self.network_map.find.field {
            field.input.clone()
        } else {
            let input = cx.new(|cx| {
                let mut input = InputState::new(window, cx).placeholder("Find in the map");
                input.set_accessibility(
                    InputAccessibility::new(Some(Role::SearchInput))
                        .with_label(Some("Find a room, a space or a person in the map".into()))
                        .with_accessibility_id(Some("kyubi.network_map.find.field".into())),
                );
                input
            });
            let heard = cx.subscribe_in(&input, window, |this: &mut Self, _, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.find_in_map(cx);
                }
            });
            self.network_map.find.field = Some(Field {
                input: input.clone(),
                _heard: heard,
            });
            input
        };
        input.update(cx, |input, cx| input.set_value("", window, cx));
        let find = &mut self.network_map.find;
        find.open = true;
        find.found.clear();
        find.at = 0;
        self.sync_focus(window, cx);
        self.network_map_acted(cx);
    }

    /// Looks for what is typed among the nodes that are shown.
    fn find_in_map(&mut self, cx: &mut Context<'_, Self>) {
        let Some(field) = &self.network_map.find.field else {
            return;
        };
        let query = fold(&field.input.read(cx).value());
        let found = if query.is_empty() {
            Vec::new()
        } else {
            let nodes: Vec<NodeRef> = self.network_map.sim.nodes.iter().map(|n| n.key).collect();
            let names: Vec<_> = nodes
                .iter()
                .map(|node| fold(&self.node_label_for(*node, Reader::Eye)))
                .collect();
            crate::matching::best(&query, &names)
                .into_iter()
                .take(SHOWN)
                .filter_map(|at| nodes.get(at).copied())
                .collect()
        };
        let find = &mut self.network_map.find;
        find.found = found;
        find.at = 0;
        cx.notify();
    }

    fn turn_found(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let find = &mut self.network_map.find;
        if let Some(to) = move_in(Some(find.at), find.found.len(), step) {
            find.at = to;
        }
        cx.notify();
    }

    /// Selects the node at `place` of those found, or the one the keys are on.
    fn take_found(
        &mut self,
        place: Option<usize>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let find = &self.network_map.find;
        let at = place.map_or(find.at, |place| place.saturating_sub(1));
        let Some(node) = find.found.get(at).copied() else {
            return;
        };
        self.leave_find(window, cx);
        self.select_network_node(Some(node), true, cx);
        self.network_map.followed = Some(node);
        self.network_map.fitted_once = true;
        self.follow_network_node();
    }

    /// Closes the field, and gives the map the keys back.
    pub(super) fn leave_find(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if std::mem::take(&mut self.network_map.find.open) {
            self.network_map.find.found.clear();
            self.sync_focus(window, cx);
            self.network_map_acted(cx);
        }
    }

    /// The field, while it is open.
    pub(super) fn map_find_handle(&self, cx: &App) -> Option<FocusHandle> {
        let find = &self.network_map.find;
        let field = find.field.as_ref().filter(|_| find.open)?;
        Some(field.input.read(cx).focus_handle(cx))
    }

    /// The field and what fits, over the map.
    pub(super) fn render_map_find(&self, p: u64, base: &str, cx: &App) -> Option<AnyElement> {
        let t = &self.tokens;
        let find = &self.network_map.find;
        let field = find.field.as_ref().filter(|_| find.open)?;
        let nothing = find.found.is_empty() && !field.input.read(cx).value().trim().is_empty();
        let shown = find.found.len();
        let rows = find
            .found
            .iter()
            .enumerate()
            .map(|(row, node)| self.found_node_row(p, base, row, *node));
        // The keys stay in the field, so what they are on is spoken here.
        let chosen = find.found.get(find.at).map(|node| {
            let name = self.node_label_for(*node, Reader::Tree);
            format!("{name}, {}", node_kind_name(node.kind))
        });
        let spoken = live_region::selection(
            "kyubi.network_map.find.selection",
            chosen.as_deref(),
            find.at,
            shown,
        );
        let list = div()
            .id(SharedString::from(format!("network-map-{p}-found")))
            .role(Role::ListBox)
            .aria_label("Nodes of that name")
            .flex()
            .flex_col()
            .gap(scaled(2.))
            .children(rows);
        Some(
            div()
                .w(scaled(280.))
                .max_w_full()
                .block_mouse_except_scroll()
                .key_context("MapFind")
                .p(scaled(6.))
                .rounded(RADIUS_OVERLAY)
                .bg(t.overlay)
                .border(OUTLINE)
                .border_color(t.divider)
                .floats()
                .flex()
                .flex_col()
                .gap(scaled(4.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(scaled(6.))
                        .px(scaled(4.))
                        .text_size(scaled(12.5))
                        .child(icon(Icon::Search, 13.).text_color(t.text_muted))
                        .child(div().flex_1().min_w_0().child(Input::new(&field.input)))
                        .child(
                            self.nm_toolbar_button(
                                p,
                                format!("{base}.find.close"),
                                "Close the search".to_owned(),
                                false,
                                Box::new(LeaveFind),
                            )
                            .child(icon(Icon::Close, 11.).text_color(t.text_muted)),
                        ),
                )
                .when(shown > 0, |d| d.child(list))
                .when(nothing, |d| {
                    d.child(
                        div()
                            .px(scaled(6.))
                            .text_size(scaled(12.))
                            .text_color(t.text_muted)
                            .child("Nothing that is shown has this name"),
                    )
                })
                .children(spoken)
                .into_any_element(),
        )
    }

    fn found_node_row(&self, p: u64, base: &str, row: usize, node: NodeRef) -> Stateful<Div> {
        let t = &self.tokens;
        let find = &self.network_map.find;
        let kind = node_kind_name(node.kind);
        let id = format!("{base}.find.item.{row}");
        let take = TakeFound {
            place: Some(row + 1),
        };
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::ListBoxOption)
            .aria_label(format!(
                "{}, {kind}",
                self.node_label_for(node, Reader::Tree)
            ))
            .aria_selected(row == find.at)
            .aria_position_in_set(row + 1)
            .aria_size_of_set(find.found.len())
            .pressable(id, click_all(p, vec![Box::new(take)]))
            .cursor_pointer()
            .px(scaled(6.))
            .py(spaced(3.))
            .rounded(RADIUS_SMALL)
            .text_size(scaled(12.5))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(scaled(8.))
            .hover(|d| d.bg(t.hover))
            .when(row == find.at, |d| d.bg(t.selection))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(t.text)
                    .child(crate::emoji::text(self.node_label_for(node, Reader::Eye))),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(scaled(11.))
                    .text_color(t.text_muted)
                    .child(kind),
            )
    }
}
