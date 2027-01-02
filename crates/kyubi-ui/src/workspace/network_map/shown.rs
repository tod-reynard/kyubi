// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Choosing what of the network map is shown (D1290, D1291): only some nodes
//! with what they are connected to, all but the hidden ones, and direct chats
//! as lines, as rooms or not at all. The bar over the map names what is
//! chosen, and each name in it takes its node out again.
//!
//! What follows from a choice is worked out in [`filter`](super::filter).

use std::collections::BTreeMap;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, Div, InteractiveElement, IntoElement as _, ParentElement as _, Role,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, div,
};
use kyubi_core::map_view::{Directs, Pick, With, busiest};
use kyubi_core::network_map::{NodeKind, NodeRef};
use kyubi_settings::groups::NetworkMapDirectChats;

use super::actions::{
    ClearFilter, DirectsArg, FilterNode, HideNode, NextDirects, NodeArg, SetDirects, ShowHidden,
    ToggleTalk,
};
use super::filter::{Choice, PeopleLine, USUAL_STEPS};
use super::node_kind_name;
use crate::accounts::Reader;
use crate::assets::{Icon, icon};
use crate::theme::shape::Depth as _;
use crate::theme::{OUTLINE, RADIUS_OVERLAY, scaled, spaced};
use crate::workspace::Workspace;

/// How many chosen nodes the bar names.
const NAMED: usize = 6;

impl Choice {
    /// Whether it leaves something out that the user picked by hand.
    pub(super) fn narrows(&self) -> bool {
        !self.chosen.is_empty() || !self.hidden.is_empty()
    }
}

pub(super) const fn directs_name(directs: Directs) -> &'static str {
    match directs {
        Directs::Lines => "lines",
        Directs::Rooms => "rooms",
        Directs::Hidden => "hidden",
    }
}

pub(super) const fn directs_of(setting: NetworkMapDirectChats) -> Directs {
    match setting {
        NetworkMapDirectChats::Lines => Directs::Lines,
        NetworkMapDirectChats::Rooms => Directs::Rooms,
        NetworkMapDirectChats::Hidden => Directs::Hidden,
    }
}

/// Registers the handlers of the choices.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &Context<'_, Workspace>) -> E {
    root.on_action(cx.listener(|this, a: &FilterNode, _, cx| {
        let Some(node) = this.node_meant(a.node, cx) else {
            return;
        };
        this.network_map.choice.pick(Pick::Choose, node);
        this.map_choice_changed(cx);
    }))
    .on_action(cx.listener(|this, a: &HideNode, _, cx| {
        let Some(node) = this.node_meant(a.node, cx) else {
            return;
        };
        this.network_map.choice.pick(Pick::Hide, node);
        this.map_choice_changed(cx);
    }))
    .on_action(cx.listener(|this, _: &ShowHidden, _, cx| {
        this.network_map.choice.hidden.clear();
        this.map_choice_changed(cx);
    }))
    .on_action(cx.listener(|this, _: &ClearFilter, _, cx| {
        let choice = &mut this.network_map.choice;
        *choice = Choice {
            directs: choice.directs,
            talk: choice.talk,
            ..Choice::default()
        };
        this.map_choice_changed(cx);
    }))
    .on_action(cx.listener(|this, _: &ToggleTalk, _, cx| {
        this.network_map.choice.talk ^= true;
        this.map_choice_changed(cx);
    }))
    .on_action(cx.listener(|this, a: &SetDirects, _, cx| {
        this.show_directs(a.directs.into_core(), cx);
    }))
    .on_action(cx.listener(|this, _: &NextDirects, _, cx| {
        let next = match this.network_map.choice.directs {
            Directs::Lines => Directs::Rooms,
            Directs::Rooms => Directs::Hidden,
            Directs::Hidden => Directs::Lines,
        };
        this.show_directs(next, cx);
    }))
}

impl Workspace {
    /// The node an action names, or the selected one.
    fn node_meant(
        &mut self,
        named: Option<NodeArg>,
        cx: &mut Context<'_, Self>,
    ) -> Option<NodeRef> {
        let node = named.map(NodeArg::into_core).or(self.network_map.selected);
        if node.is_none() {
            self.say("Refused: select a node of the map first", cx);
        }
        node
    }

    fn show_directs(&mut self, directs: Directs, cx: &mut Context<'_, Self>) {
        if self.network_map.choice.directs != directs {
            self.network_map.choice.directs = directs;
            self.map_choice_changed(cx);
        }
    }

    /// Makes the graph of the new choice, and brings all of it into view.
    fn map_choice_changed(&mut self, cx: &mut Context<'_, Self>) {
        let map = &mut self.network_map;
        map.choosing_account = None;
        map.followed = None;
        map.fitted_once = false;
        self.rebuild_network_map_graph(cx);
        self.network_map_acted(cx);
    }

    /// The names of what is chosen, over the map; each takes its node out of
    /// the filter. Nothing while everything is shown.
    pub(super) fn render_map_filter(&self, p: u64, base: &str) -> Option<Stateful<Div>> {
        let t = &self.tokens;
        let choice = &self.network_map.choice;
        if !choice.narrows() {
            return None;
        }
        let chosen = choice
            .chosen
            .iter()
            .take(NAMED)
            .enumerate()
            .map(|(i, &node)| {
                let what = node_kind_name(node.kind);
                self.nm_toolbar_button(
                    p,
                    format!("{base}.filter.chosen.{i}"),
                    format!(
                        "Take the {what} {} out of the filter",
                        self.node_label(node)
                    ),
                    true,
                    Box::new(FilterNode {
                        node: Some(NodeArg::from_core(node)),
                    }),
                )
                .max_w(scaled(180.))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(crate::emoji::text(self.node_label_for(node, Reader::Eye))),
                )
                .child(icon(Icon::Close, 10.).text_color(t.text_muted))
            });
        let more = choice.chosen.len().saturating_sub(NAMED);
        let steps = (!choice.chosen.is_empty()).then(|| match choice.steps {
            0 => "without connections".to_owned(),
            USUAL_STEPS => "and connections".to_owned(),
            steps => format!("and {steps} connections far"),
        });
        let hidden = (!choice.hidden.is_empty()).then(|| {
            self.nm_toolbar_button(
                p,
                format!("{base}.filter.hidden"),
                format!("Show the {} hidden nodes again", choice.hidden.len()),
                false,
                Box::new(ShowHidden),
            )
            .child(icon(Icon::EyeOff, 11.).text_color(t.text_muted))
            .child(format!("{} hidden", choice.hidden.len()))
        });
        let word = |text: String| div().text_color(t.text_muted).child(text);
        Some(
            div()
                .id(SharedString::from(format!("network-map-{p}-filter")))
                .role(Role::Group)
                .aria_label("What the map is narrowed to")
                .max_w_full()
                .block_mouse_except_scroll()
                .px(scaled(8.))
                .py(spaced(4.))
                .rounded(RADIUS_OVERLAY)
                .bg(t.overlay.opacity(if t.high_contrast { 0.98 } else { 0.92 }))
                .border(OUTLINE)
                .border_color(t.divider)
                .floats()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(scaled(5.))
                .text_size(scaled(11.))
                .when(!choice.chosen.is_empty(), |d| {
                    d.child(word("Only".to_owned()))
                })
                .children(chosen)
                .when(more > 0, |d| d.child(word(format!("{more} more"))))
                .children(steps.map(word))
                .children(hidden)
                .child(
                    self.nm_toolbar_button(
                        p,
                        format!("{base}.filter.clear"),
                        "Show everything in the map again".to_owned(),
                        false,
                        Box::new(ClearFilter),
                    )
                    .child("Show all"),
                ),
        )
    }

    /// What the inspector offers for the selected node.
    pub(super) fn render_map_filter_offers(&self, p: u64, base: &str, node: NodeRef) -> Div {
        let t = &self.tokens;
        let chosen = &self.network_map.choice.chosen;
        let is_chosen = chosen.contains(&node);
        let title = match (is_chosen, chosen.len()) {
            (true, 1) => "Show all again",
            (true, _) => "Take out of filter",
            (false, 0) => "Show only this",
            (false, _) => "Show this too",
        };
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(scaled(4.))
            .child(
                self.nm_toolbar_button(
                    p,
                    format!("{base}.inspector.only"),
                    title.to_owned(),
                    is_chosen,
                    Box::new(FilterNode::default()),
                )
                .child(title),
            )
            .child(
                self.nm_toolbar_button(
                    p,
                    format!("{base}.inspector.hide"),
                    "Hide this node".to_owned(),
                    false,
                    Box::new(HideNode::default()),
                )
                .child(icon(Icon::EyeOff, 11.).text_color(t.text_muted))
                .child("Hide"),
            )
    }

    /// How direct chats are shown, in the controls.
    pub(super) fn render_map_directs(&self, p: u64, base: &str) -> AnyElement {
        let t = &self.tokens;
        let now = self.network_map.choice.directs;
        let segments = [
            (DirectsArg::Lines, "Lines"),
            (DirectsArg::Rooms, "Rooms"),
            (DirectsArg::Hidden, "Off"),
        ]
        .map(|(directs, title)| {
            let core = directs.into_core();
            self.nm_segment(
                p,
                format!("{base}.directs.{}", directs_name(core)),
                format!("Direct chats: {title}"),
                now == core,
                Box::new(SetDirects { directs }),
            )
            .flex_1()
            .justify_center()
            .child(title)
        });
        div()
            .flex()
            .flex_col()
            .gap(scaled(4.))
            .child(
                div()
                    .text_size(scaled(11.))
                    .text_color(t.text_muted)
                    .child("Direct chats"),
            )
            .child(self.nm_segment_track().w_full().children(segments))
            .into_any_element()
    }

    /// Those to whom a line goes from `node`, a person or an own account, the
    /// busiest first.
    pub(super) fn partners(&self, node: NodeRef) -> Vec<(NodeRef, PeopleLine)> {
        let lines = self.network_map.lines_between.iter();
        let mut partners: Vec<_> = lines
            .filter_map(|line| match line.ends {
                [a, b] if a == node => Some((b, *line)),
                [a, b] if b == node => Some((a, *line)),
                _ => None,
            })
            .collect();
        partners.sort_by_key(|(_, line)| std::cmp::Reverse(line.weight));
        partners
    }

    /// The accounts that can open what `node` stands for, each with the room
    /// it would open: the room itself, or the direct chat with the person
    /// where that is drawn as a line, the busiest of several.
    pub(super) fn rooms_to_open(&self, node: NodeRef) -> Vec<(u64, u64)> {
        let map = &self.network_map;
        if node.kind != NodeKind::Person {
            let room = (node.kind == NodeKind::Room).then(|| {
                map.graph
                    .nodes
                    .iter()
                    .find(|n| n.kind == node.kind && n.id == node.id)
            });
            return room
                .flatten()
                .map_or_default(|room| room.seen_by.iter().map(|&a| (a, room.id)).collect());
        }
        // By account, its chats with the person in the order of the rooms.
        let mut with: BTreeMap<u64, (Vec<u64>, Vec<With>)> = BTreeMap::new();
        for (&room, chat) in &map.chats {
            if !chat.people.contains(&node) {
                continue;
            }
            let own = chat.people.iter();
            for own in own.filter(|who| who.kind == NodeKind::Account) {
                // The account that has it as a direct chat opens it.
                let has = usize::try_from(own.id).is_ok_and(|own| {
                    let meta = map.room_meta.get(&room);
                    meta.is_some_and(|meta| meta.direct_to.contains(&own))
                });
                if !has {
                    continue;
                }
                let (rooms, chats) = with.entry(own.id).or_default();
                rooms.push(room);
                chats.push(With {
                    people: chat.people.len(),
                    messages: chat.messages,
                });
            }
        }
        with.iter()
            .filter_map(|(&own, (rooms, chats))| Some((own, *rooms.get(busiest(chats)?)?)))
            .collect()
    }
}
