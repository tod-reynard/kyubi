// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How the nodes of the network map look (D1294): each type in a shape of its
//! own or all as circles, in their own colours or one for each type, with
//! pictures or without, and what the size of a space counts.

use std::rc::Rc;

use gpui::{Context, Div, Hsla, InteractiveElement, ParentElement as _, Styled as _, div};
use kyubi_core::network_map::{NodeKind, NodeRef};
use kyubi_matrix::account::avatars::AvatarWant;
use kyubi_settings::groups::{
    NetworkMap as Settings, NetworkMapNodeColour as Colour, NetworkMapNodeShape as Shape,
};

use super::actions::{ToggleCircles, TogglePictures, ToggleSpaceRooms, ToggleTypeColours};
use crate::picture::Picture;
use crate::theme::{Tokens, scaled};
use crate::workspace::Workspace;

/// How the nodes look.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) struct Look {
    /// Every node is a circle.
    pub circles: bool,
    /// A node's colour says what it is, and not which one.
    pub by_type: bool,
    /// Nodes with a picture show it where it fits.
    pub pictures: bool,
    /// A space's size counts the members of its rooms too.
    pub space_rooms: bool,
}

/// A picture of a node: who loads it, and which.
pub(super) type Pictured = (usize, AvatarWant);

impl Look {
    /// Takes over each of `now` that is not as it `was`.
    pub(super) fn follow(&mut self, now: &Settings, was: Option<&Settings>) {
        if was.is_none_or(|was| was.node_shape != now.node_shape) {
            self.circles = now.node_shape == Shape::Circle;
        }
        if was.is_none_or(|was| was.node_colour != now.node_colour) {
            self.by_type = now.node_colour == Colour::Type;
        }
        if was.is_none_or(|was| was.pictures != now.pictures) {
            self.pictures = now.pictures;
        }
        if was.is_none_or(|was| was.count_space_rooms != now.count_space_rooms) {
            self.space_rooms = now.count_space_rooms;
        }
    }
}

/// The colour of every node of `kind`: of the theme's identity colours those
/// that lie furthest apart in its list.
pub(super) fn type_colour(tokens: &Tokens, kind: NodeKind) -> Hsla {
    let palette = &tokens.identity;
    let anchors = palette.anchors.min(palette.colours.len());
    let quarter = match kind {
        NodeKind::Room => 0,
        NodeKind::Space => 1,
        NodeKind::Person => 2,
        NodeKind::Account => 3,
    };
    let at = quarter * anchors / 4;
    palette.colours.get(at).copied().unwrap_or(tokens.text)
}

/// Registers the handlers of the looks.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &Context<'_, Workspace>) -> E {
    root.on_action(cx.listener(|this, _: &ToggleCircles, _, cx| {
        this.network_map.look.circles ^= true;
        this.network_map_acted(cx);
    }))
    .on_action(cx.listener(|this, _: &ToggleTypeColours, _, cx| {
        this.network_map.look.by_type ^= true;
        this.network_map.colours.take();
        this.network_map_acted(cx);
    }))
    .on_action(cx.listener(|this, _: &TogglePictures, _, cx| {
        this.network_map.look.pictures ^= true;
        this.network_map_acted(cx);
    }))
    .on_action(cx.listener(|this, _: &ToggleSpaceRooms, _, cx| {
        this.network_map.look.space_rooms ^= true;
        this.rebuild_network_map_graph(cx);
        this.network_map_acted(cx);
    }))
}

impl Workspace {
    /// The picture of `node`, if it is here. One that isn't is asked of the
    /// account's own store, and of no server: opening the map would otherwise
    /// ask for hundreds at once.
    pub(super) fn node_picture(&self, node: NodeRef) -> Option<Rc<Picture>> {
        let map = &self.network_map;
        let (account, want) = match node.kind {
            NodeKind::Account => return self.held_account_image(usize::try_from(node.id).ok()?),
            NodeKind::Person => map.person_meta.get(&node.id)?.picture?,
            NodeKind::Room | NodeKind::Space => map.room_meta.get(&node.id)?.picture?,
        };
        self.avatar_image(account, want)
    }

    /// The looks, in the controls.
    pub(super) fn render_map_looks(&self, p: u64, base: &str) -> Div {
        let look = self.network_map.look;
        div()
            .flex()
            .flex_col()
            .gap(scaled(6.))
            .child(self.nm_switch_row(
                p,
                format!("{base}.look.circles"),
                "Every node as a circle",
                look.circles,
                Box::new(ToggleCircles),
            ))
            .child(self.nm_switch_row(
                p,
                format!("{base}.look.colours"),
                "One colour for each type",
                look.by_type,
                Box::new(ToggleTypeColours),
            ))
            .child(self.nm_switch_row(
                p,
                format!("{base}.look.pictures"),
                "Pictures",
                look.pictures,
                Box::new(TogglePictures),
            ))
            .child(self.nm_switch_row(
                p,
                format!("{base}.look.space_rooms"),
                "Count rooms in a space's size",
                look.space_rooms,
                Box::new(ToggleSpaceRooms),
            ))
    }
}
