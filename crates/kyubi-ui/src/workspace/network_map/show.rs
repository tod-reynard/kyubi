// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! "Show in network map": from a room, a space or a person anywhere in the
//! window to their node of the map, which opens, selects it and has it in
//! the middle.
//!
//! What the map leaves out at that moment is put right as far as the user
//! would do it by hand: another account's filter is taken off, and people
//! are shown. Where that is not enough the status line says why.

use gpui::{Context, InteractiveElement, Window};
use kyubi_core::network_map::{NodeKind, NodeRef};

use super::actions::{ShowPerson, ShowRoom};
use crate::views::ViewKind;
use crate::workspace::{PanelKind, Workspace};

/// Whom or what the map is to show, by its number in the profile.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sought {
    Room(u64),
    Person(u64),
}

/// What the map is asked to show, and not showing yet.
#[derive(Clone, Copy, Debug)]
pub(super) struct Wanted {
    sought: Sought,
    /// The reading of the accounts that has to be in before the map may say
    /// that it isn't there.
    reading: u64,
}

/// Registers the handlers of both actions.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &Context<'_, Workspace>) -> E {
    root.on_action(cx.listener(|this, a: &ShowRoom, window, cx| {
        this.show_room_in_map(a.space, window, cx);
    }))
    .on_action(cx.listener(|this, _: &ShowPerson, window, cx| {
        this.show_person_in_map(window, cx);
    }))
}

impl Workspace {
    /// Shows the space the action names, the navigator's selected room or
    /// space, or the room of the focused panel.
    fn show_room_in_map(
        &mut self,
        space: Option<u64>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let focused = self.panel_kind(self.layout.focused_panel());
        let at = if let Some(space) = space {
            Some((
                self.nav.account,
                kyubi_matrix::account::rows::RoomKey(space),
            ))
        } else if focused == PanelKind::View(ViewKind::Navigator) {
            self.nav_selected().map(|row| (self.nav.account, row.room))
        } else {
            self.room_in_focus()
        };
        let Some((account, room)) = at else {
            return self.say("Refused: go to a room first", cx);
        };
        let handle = self.accounts.get(account).map(|a| &a.handle);
        let Some(shared) = handle.and_then(|handle| handle.shared_room(room)) else {
            return self.say("Refused: the account is not connected yet", cx);
        };
        self.show_in_map(Sought::Room(shared), window, cx);
    }

    /// Shows the person of the focused panel, or the one selected in it.
    fn show_person_in_map(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let (account, person) = match self.person_shown_or_chosen() {
            Ok(whom) => whom,
            Err(why) => return self.say(why, cx),
        };
        let handle = self.accounts.get(account).map(|a| &a.handle);
        let Some(shared) = handle.and_then(|handle| handle.shared_user(person.user)) else {
            return self.say("Refused: the account is not connected yet", cx);
        };
        self.show_in_map(Sought::Person(shared), window, cx);
    }

    fn show_in_map(&mut self, sought: Sought, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.open_network_map(window, cx);
        // Opening it began a reading; the one before may lack what is new.
        self.network_map.wanted = Some(Wanted {
            sought,
            reading: self.network_map.generation,
        });
        self.find_wanted_node(cx);
    }

    /// The node `sought` is, where the map has one: an own account stands for
    /// its user.
    fn node_sought(&self, sought: Sought) -> Option<NodeRef> {
        let nm = &self.network_map;
        let own = |user: u64| {
            let of = |(_, snap): &(_, kyubi_matrix::account::network_map::NetworkMapSnapshot)| {
                snap.own_user_id == user
            };
            let (index, _) = nm.snapshots.iter().find(|(_, read)| of(read))?;
            u64::try_from(*index).ok()
        };
        let fits = |kind: NodeKind, id: u64| match sought {
            Sought::Room(room) => matches!(kind, NodeKind::Room | NodeKind::Space) && id == room,
            Sought::Person(user) => match kind {
                NodeKind::Person => id == user,
                NodeKind::Account => own(user) == Some(id),
                NodeKind::Room | NodeKind::Space => false,
            },
        };
        let node = nm.graph.nodes.iter().find(|n| fits(n.kind, n.id))?;
        Some(NodeRef {
            kind: node.kind,
            id: node.id,
        })
    }

    /// Selects what the map was asked to show once it is there. Each time the
    /// graph was made again this asks anew.
    pub(super) fn find_wanted_node(&mut self, cx: &mut Context<'_, Self>) {
        let Some(wanted) = self.network_map.wanted else {
            return;
        };
        if let Some(node) = self.node_sought(wanted.sought) {
            self.network_map.wanted = None;
            self.select_network_node(Some(node), true, cx);
            self.network_map.followed = Some(node);
            self.follow_network_node();
            self.network_map_acted(cx);
            return;
        }
        let person = matches!(wanted.sought, Sought::Person(_));
        if self.network_map.account_filter.take().is_some()
            || (person && !std::mem::replace(&mut self.network_map.show_people, true))
        {
            self.rebuild_network_map_graph(cx);
            return;
        }
        if self.network_map.collected < wanted.reading {
            return;
        }
        self.network_map.wanted = None;
        let why = match wanted.sought {
            Sought::Room(_) => "The map has only rooms and spaces that an account has joined",
            Sought::Person(user) => {
                let snaps = &self.network_map.snapshots;
                let known = snaps
                    .values()
                    .any(|(_, snap)| snap.people.iter().any(|p| p.shared_id == user));
                if known {
                    "The people limits leave this person out of the map: raise them in its controls"
                } else {
                    "The map does not know this person's rooms yet: fetch the member lists there"
                }
            }
        };
        self.say(why, cx);
    }

    /// Keeps the node that was asked for in the middle while the map settles.
    pub(super) fn follow_network_node(&mut self) {
        let nm = &mut self.network_map;
        let Some((wx, wy)) = nm.followed.and_then(|node| nm.sim.pos_of(node)) else {
            return;
        };
        let (w, h) = self.network_canvas_dims();
        let camera = &mut self.network_map.camera;
        camera.tx = w.mul_add(0.5, -(wx * camera.zoom));
        camera.ty = h.mul_add(0.5, -(wy * camera.zoom));
    }
}
