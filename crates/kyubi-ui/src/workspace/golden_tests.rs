// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Golden semantic snapshots of views
//! ([testing-and-automation.md, layers 4 and 6](../../../../docs/testing-and-automation.md#6-snapshot-tests)):
//! the semantic snapshot (D25) of the default layout, of the navigator and
//! of a timeline panel, each in a fixed state, pinned as insta snapshots.
//! A change to what a view reports is a snapshot diff its commit
//! justifies. The account has a fixed `acct-id`, and no snapshot holds the
//! accounts list, so no snapshot holds an identifier.

use std::sync::Arc;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, Tab};
use kyubi_matrix::account::rows::{
    RoomEntry, RoomKey, RowContent, RowKey, SendState, SentAs, TimelineRow,
};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::KeymapPreset;

use super::Workspace;
use crate::accounts::{AccountModel, Marker};
use crate::snapshot::{NodeSnap, PanelSnap};

/// An actor that takes every command and answers none.
struct Quiet;

impl AccountHandle for Quiet {
    fn acct(&self) -> AcctId {
        AcctId::from_u128(1)
    }

    fn command(&self, _command: Command) -> Result<(), ActorGone> {
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A message row with `key` from `sender`.
fn message(key: u64, sender: &str, own: bool, body: &str) -> TimelineRow {
    TimelineRow {
        time: None,
        key: RowKey(key),
        sender: None,
        sender_name: sender.to_owned(),
        sender_id: None,
        own,
        send_state: SendState::Remote,
        content: RowContent::Message {
            body: body.to_owned(),
            sent_as: SentAs::Text,
        },
        pool: None,
        source: None,
        pooled_html: None,
        fallback: None,
        poll: None,
        thread: None,
        pinned: false,
        face: kyubi_matrix::account::avatars::Face::default(),
        mention: false,
        everyone: false,
        edited: false,
        reply: None,
        reactions: Vec::new(),
        readers: Vec::new(),
    }
}

/// A workspace in a test window with Vim's keys bound and one
/// account, `Account 1`, which has joined rooms 1 (`general`, two loaded
/// messages) and 2 (`Bob`, a direct chat).
fn workspace(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::keymap::bind_preset(cx, KeymapPreset::Vim);
    });
    let (workspace, cx) = cx.add_window_view(Workspace::new);
    workspace.update(cx, |ws, _| {
        let handle: Arc<dyn AccountHandle> = Arc::new(Quiet);
        let mut model = AccountModel {
            removed: false,
            policy: kyubi_core::egress::NetworkPolicy::Direct,
            acct: handle.acct(),
            handle,
            label: "Account 1".to_owned(),
            profile: "default".to_owned(),
            marker: Marker::default(),
            navigator: kyubi_settings::groups::Navigator::default(),
            space_orders: std::collections::HashMap::new(),
            levels: std::collections::HashMap::new(),
            ordinary_everyone: std::collections::HashSet::new(),
            muted_by_level: false,
            silenced: std::collections::HashSet::new(),
            heard: crate::heard::HeardNotes::default(),
            homeserver: "https://hs.invalid".to_owned(),
            state: kyubi_matrix::account::actor::AccountState::Syncing,
            rooms: eyeball_im::Vector::new(),
            timelines: std::collections::HashMap::new(),
            typing: std::collections::HashMap::new(),
            redact_rights: std::collections::HashMap::new(),
            held: std::collections::HashMap::new(),
            identities: std::collections::HashMap::new(),
            spaces: eyeball_im::Vector::new(),
            strip: eyeball_im::Vector::new(),
            space_moves: 0,
            outside_spaces: Vec::new(),
            order: 0,
            tab_rooms: eyeball_im::Vector::new(),
            out: Vec::new(),
            deleted: Vec::new(),
            tab_rooms_for: Some(Tab::Outside),
            space_children: Vec::new(),
            told: crate::accounts::Told::default(),
            own_profile: None,
            most_used: Vec::new(),
            gone: Vec::new(),
            user_id: None,
        };
        let rooms = [
            RoomEntry {
                membership: kyubi_matrix::account::rows::Membership::Joined,
                messages: 0,
                notifications: 0,
                room: RoomKey(1),
                name: "general".to_owned(),
                direct: false,
                highlights: 0,
                everyone: 0,
                silent: 0,
                space: false,
                encrypted: true,
                topic: None,
                face: kyubi_matrix::account::avatars::Face::default(),
                address: "#room:example.org".to_owned(),
                direct_with: Vec::new(),
                latest: None,
            },
            RoomEntry {
                membership: kyubi_matrix::account::rows::Membership::Joined,
                messages: 0,
                notifications: 0,
                room: RoomKey(2),
                name: "Bob".to_owned(),
                direct: true,
                highlights: 1,
                everyone: 0,
                silent: 0,
                space: false,
                encrypted: true,
                topic: None,
                face: kyubi_matrix::account::avatars::Face::default(),
                address: "#room:example.org".to_owned(),
                direct_with: Vec::new(),
                latest: None,
            },
        ];
        // The pinned tab, rooms outside spaces, holds both.
        model.rooms.extend(rooms.iter().cloned());
        model.tab_rooms.extend(rooms);
        model.timelines.insert(
            RoomKey(1),
            [
                message(1, "Carol", false, "Hello"),
                message(2, "Account 1", true, "Hi, Carol"),
            ]
            .into_iter()
            .collect(),
        );
        ws.accounts.push(model);
    });
    cx.run_until_parked();
    (workspace, cx)
}

/// Every panel of `node`, in tree order.
fn panels_of(node: &NodeSnap, out: &mut Vec<String>) {
    match node {
        NodeSnap::Split { children, .. } => {
            for child in children {
                panels_of(child, out);
            }
        }
        NodeSnap::TabGroup { panels, .. } => {
            out.extend(panels.iter().map(|p: &PanelSnap| format!("{p:#?}")));
        }
    }
}

/// The focused panel's semantic snapshot.
fn focused_panel(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let snap = ws.snapshot(cx);
        let mut all = Vec::new();
        for region in &snap.regions {
            if let Some(tree) = &region.tree {
                panels_of(tree, &mut all);
            }
        }
        let wanted = format!("id: {},", snap.focus_panel);
        all.into_iter()
            .find(|p| p.lines().nth(1).is_some_and(|l| l.trim() == wanted))
            .unwrap_or_default()
    })
}

/// The regions of a new window: which docks show, their sizes and the
/// panels each holds, with their models.
#[gpui::test]
fn the_default_layout_is_pinned(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    let regions = cx.update(|_, cx| format!("{:#?}", workspace.read(cx).snapshot(cx).regions));
    insta::assert_snapshot!("default_layout", regions);
}

/// The navigator, browsing the one account: its rail, the pinned tab and
/// that tab's two rooms.
#[gpui::test]
fn the_navigator_is_pinned(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_view(crate::views::ViewKind::Navigator, window, cx);
    });
    cx.run_until_parked();
    let panel = focused_panel(&workspace, cx);
    assert!(panel.contains("Navigator"), "{panel}");
    insta::assert_snapshot!("navigator", panel);
}

/// A timeline panel of room 1 with its two loaded messages.
#[gpui::test]
fn a_timeline_panel_is_pinned(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = focused_panel(&workspace, cx);
    assert!(panel.contains("Timeline"), "{panel}");
    insta::assert_snapshot!("timeline", panel);
}
