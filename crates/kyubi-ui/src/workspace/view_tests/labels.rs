// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the label data the models now carry (`labels.rs`): a
//! timeline row's time and a room entry's unread badge reach the panels'
//! snapshots, and the navigator labels each entry with its own badge.
//! The labels' wording is pinned by `labels.rs`'s unit tests; reading the
//! labels from the OS accessibility tree is the GUI tier's.

use std::sync::Arc;

use eyeball_im::VectorDiff;
use gpui::{TestAppContext, VisualTestContext};
use kyubi_core::layout::OpenKind;
use kyubi_core::levels::{Level, LevelFrom, RoomLevel};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, Tab};
use kyubi_matrix::account::rows::{
    RoomEntry, RoomKey, RowContent, RowKey, SendState, SentAs, TimelineRow,
};
use kyubi_matrix::storage::AcctId;

use super::rich::Quiet;
use super::workspace;
use crate::snapshot::ModelSnap;

/// 2026-12-13 09:05:30.250 UTC.
const MS: u64 = 1_797_152_730_250;

fn row(key: u64, content: RowContent, time: Option<u64>) -> TimelineRow {
    TimelineRow {
        key: RowKey(key),
        sender: None,
        sender_name: "Carol".to_owned(),
        sender_id: None,
        own: false,
        send_state: SendState::Remote,
        content,
        pool: None,
        source: None,
        pooled_html: None,
        fallback: None,
        poll: None,
        thread: None,
        pinned: false,
        time,
        face: kyubi_matrix::account::avatars::Face::default(),
        mention: false,
        everyone: false,
        edited: false,
        reply: None,
        reactions: Vec::new(),
        readers: Vec::new(),
    }
}

/// A timeline's snapshot gives each row's time as the event says it, in
/// milliseconds, and none for a row whose event did not give one; the
/// virtual row stays out of the snapshot, as before.
#[gpui::test]
fn a_rows_snapshot_carries_its_time(cx: &mut TestAppContext) {
    let handle: Arc<dyn AccountHandle> = Arc::new(Quiet {
        acct: AcctId::new_random(),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let message = |body: &str| RowContent::Message {
        body: body.to_owned(),
        sent_as: SentAs::Text,
    };
    let diffs = vec![VectorDiff::Reset {
        values: [
            row(
                4,
                RowContent::Virtual(kyubi_matrix::account::rows::Divider::ReadMarker),
                None,
            ),
            row(5, message("Hello"), Some(MS)),
            row(6, message("again"), None),
        ]
        .into_iter()
        .collect(),
    }];
    workspace.update(cx, |ws, cx| {
        let batch = ws
            .accounts
            .get_mut(0)
            .map(|m| m.apply_timeline(RoomKey(1), diffs, &[]));
        if let Some(batch) = batch {
            ws.timeline_batch(0, RoomKey(1), &batch, cx);
        }
    });
    cx.run_until_parked();
    let times = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Timeline { rows, .. }) => {
                rows.iter().map(|r| (r.key, r.time)).collect::<Vec<_>>()
            }
            _ => Vec::new(),
        }
    });
    assert_eq!(times, [(5, Some(MS)), (6, None)]);
}

/// The navigator's snapshot gives each room entry the core's marks over
/// the room list's counts, and the label it draws reads that entry's
/// badge, not another's.
#[gpui::test]
fn a_room_entrys_badge_is_in_its_snapshot_and_label(cx: &mut TestAppContext) {
    let handle: Arc<dyn AccountHandle> = Arc::new(Quiet {
        acct: AcctId::new_random(),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        let tab = ws.nav.tab;
        if let Some(model) = ws.accounts.get_mut(0) {
            // (key, name, messages, notifications, mentions)
            for (key, name, messages, notifications, highlights) in [
                (1, "general", 0, 0, 0),
                (2, "random", 7, 3, 1),
                (3, "quiet", 2, 0, 0),
            ] {
                model.tab_rooms.push_back(RoomEntry {
                    membership: kyubi_matrix::account::rows::Membership::Joined,
                    room: RoomKey(key),
                    name: name.to_owned(),
                    direct: false,
                    highlights,
                    everyone: 0,
                    silent: 0,
                    messages,
                    notifications,
                    space: false,
                    encrypted: true,
                    topic: None,
                    face: kyubi_matrix::account::avatars::Face::default(),
                    address: "#room:example.org".to_owned(),
                    direct_with: Vec::new(),
                    latest: None,
                });
            }
            model.tab_rooms_for = Some(tab);
        }
        ws.open_view(crate::views::ViewKind::Navigator, window, cx);
    });
    cx.run_until_parked();
    let (entries, labels) = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let entries = match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Navigator { entries, .. }) => entries
                .into_iter()
                .map(|e| (e.room, e.unread, e.count, e.mentions))
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        let labels = ["general", "random", "quiet"]
            .iter()
            .zip(1..)
            .map(|(name, key)| {
                super::super::labels::entry_label(
                    name,
                    ws.nav_badge(RoomKey(key)),
                    None,
                    "Account 1",
                )
            })
            .collect::<Vec<_>>();
        (entries, labels)
    });
    assert_eq!(
        entries,
        [(1, false, 0, 0), (2, true, 1, 1), (3, true, 0, 0)]
    );
    assert_eq!(
        labels,
        [
            "general, nothing unread, as Account 1",
            "random, 1 mention, as Account 1",
            "quiet, unread, as Account 1",
        ]
    );
}

/// D501: a space on the rail and a folded subspace have the number of all
/// the rooms in them, through their subspaces, with a room that is in
/// several counted once, though the spaces go round in a circle. A room its
/// level mutes adds nothing, and a space with nothing but activity has no
/// number.
#[gpui::test]
fn a_space_s_number_counts_each_room_once(cx: &mut TestAppContext) {
    let handle: Arc<dyn AccountHandle> = Arc::new(Quiet {
        acct: AcctId::new_random(),
    });
    let (workspace, cx) = workspace(cx, handle);
    let entry = |key: u64, name: &str, messages, highlights| RoomEntry {
        membership: kyubi_matrix::account::rows::Membership::Joined,
        room: RoomKey(key),
        name: name.to_owned(),
        direct: false,
        highlights,
        everyone: 0,
        silent: 0,
        messages,
        notifications: messages,
        space: key >= 10,
        encrypted: true,
        topic: None,
        face: kyubi_matrix::account::avatars::Face::default(),
        address: "#room:example.org".to_owned(),
        direct_with: Vec::new(),
        latest: None,
    };
    workspace.update_in(cx, |ws, window, cx| {
        let model = &mut ws.accounts[0];
        model.rooms = [
            entry(1, "general", 5, 2),
            entry(2, "random", 1, 1),
            entry(3, "quiet", 4, 0),
            entry(4, "outside", 1, 0),
            entry(10, "work", 0, 0),
            entry(11, "team", 0, 0),
            entry(12, "archive", 0, 0),
        ]
        .into_iter()
        .collect();
        let held = |space, children: &[u64]| kyubi_core::room_tree::SpaceChildren {
            space,
            children: children.to_vec(),
        };
        model.space_children = vec![
            held(10, &[11, 1, 3]),
            held(11, &[1, 12]),
            held(12, &[2, 10]),
        ];
        model.strip.clear();
        model
            .strip
            .push_back(kyubi_matrix::account::rows::SpaceTab {
                space: RoomKey(10),
                name: "work".to_owned(),
                face: kyubi_matrix::account::avatars::Face::default(),
            });
        model.tab_rooms = [entry(11, "team", 0, 0), entry(1, "general", 5, 2)]
            .into_iter()
            .collect();
        ws.nav.tab = Tab::Space(RoomKey(10));
        ws.accounts[0].tab_rooms_for = Some(ws.nav.tab);
        ws.navigator.fold_too(0, &[RoomKey(11)]);
        ws.open_view(crate::views::ViewKind::Navigator, window, cx);
    });
    cx.run_until_parked();
    let marks = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let Some(ModelSnap::Navigator { tabs, entries, .. }) =
                ws.panel_model(ws.layout.focused_panel(), cx)
            else {
                panic!("the navigator is focused");
            };
            let tabs: Vec<_> = tabs.iter().map(|t| (t.unread, t.mentions)).collect();
            let folded = entries.iter().find(|e| e.space).expect("the subspace");
            (tabs, (folded.unread, folded.mentions))
        })
    };
    let (tabs, folded) = marks(cx);
    assert_eq!(tabs, [(true, 0), (false, 0), (true, 3)]);
    assert_eq!(folded, (true, 3), "through the circle too");
    let set = |cx: &mut VisualTestContext, rooms: &[u64]| {
        let from = LevelFrom::Room;
        let level = Level::Mute;
        let levels = rooms
            .iter()
            .map(|room| (RoomKey(*room), RoomLevel { level, from }))
            .collect();
        workspace.update(cx, |ws, cx| {
            ws.account_event(0, AccountEvent::Levels(levels), cx);
        });
        marks(cx)
    };
    let (tabs, folded) = set(cx, &[2]);
    assert_eq!((tabs[2], folded), ((true, 2), (true, 2)));
    let (tabs, _) = set(cx, &[1, 2]);
    assert_eq!(tabs[2], (true, 0), "activity alone is a dot");
    let (tabs, _) = set(cx, &[1, 2, 3]);
    assert_eq!(tabs[2], (false, 0));
}
