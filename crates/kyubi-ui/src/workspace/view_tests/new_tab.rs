// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the new-tab panel (`new_tab.rs`, D104, D112):
//! `workspace::NewTab` opens one in the centre, its snapshot lists the rooms
//! and the views no panel shows without a Matrix identifier, its filter
//! narrows the list, and what is chosen opens in its place, a room as a
//! second view of one already open, under its own account even when the
//! list moved since it was drawn; the split keys open one in the new group
//! (D105).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{Entity, TestAppContext, VisualTestContext, px, size};
use kyubi_core::layout::{NodeId, OpenKind, PanelId, Region};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::rows::{RoomEntry, RoomKey};
use kyubi_matrix::storage::AcctId;

use super::super::switcher::Destination;
use super::super::{PanelKind, SettingsOf, Workspace};
use super::{Joined, workspace, workspace_of};
use crate::actions;
use crate::snapshot::{ModelSnap, NewTabEntrySnap};
use crate::views::ViewKind;

/// A workspace with one account that has joined room 1, `general`.
fn joined(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let handle: Arc<dyn AccountHandle> = Arc::new(Joined {
        acct: AcctId::new_random(),
        rooms: Vec::new(),
    });
    workspace(cx, handle)
}

/// The focused panel, its kind, its group and its tab index there.
fn focused(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (PanelId, PanelKind, NodeId, usize) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel();
        let group = ws.layout.group_of(panel).expect("a live panel");
        let index = match ws.layout.node(group) {
            Some(kyubi_core::layout::NodeView::TabGroup { panels, .. }) => panels
                .iter()
                .position(|p| *p == panel)
                .expect("in its group"),
            _ => panic!("not a tab group"),
        };
        (panel, ws.panel_kind(panel), group, index)
    })
}

/// The focused new-tab panel's filter, entries and selection.
fn listing(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (String, Vec<NewTabEntrySnap>, Option<usize>) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::NewTab {
                filter,
                entries,
                selected,
            }) => (filter, entries, selected),
            _ => panic!("the focused panel is not a new-tab panel"),
        }
    })
}

/// How many panels show the timeline of (account 0, room 1).
fn general_panels(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout
            .panels()
            .into_iter()
            .filter(|p| ws.panel_kind(*p) == PanelKind::Timeline(0, RoomKey(1)))
            .count()
    })
}

/// `workspace::NewTab` puts a new-tab panel in the centre whose snapshot
/// lists the account's room and then the views no panel shows, the
/// navigator being open in its dock; nothing in it is a Matrix identifier.
/// Typing narrows the list, and `enter` opens the room in the panel's
/// place, at its tab index, which takes the focus.
#[gpui::test]
fn a_new_tab_lists_what_opens_and_opens_a_room_in_its_place(cx: &mut TestAppContext) {
    let (workspace, cx) = joined(cx);
    cx.dispatch_action(actions::NewTab);
    cx.run_until_parked();
    let (tab, kind, group, index) = focused(&workspace, cx);
    assert_eq!(kind, PanelKind::View(ViewKind::NewTab));
    let region = cx.update(|_, cx| workspace.read(cx).layout.region_of(group));
    assert_eq!(
        region,
        Some(Region::Centre),
        "a new tab lands in the centre"
    );

    let (filter, entries, selected) = listing(&workspace, cx);
    assert_eq!(filter, "");
    assert_eq!(selected, Some(0));
    let offered: Vec<(&str, Option<usize>, Option<u64>, &str)> = entries
        .iter()
        .map(|e| (e.view, e.account, e.room, e.name.as_str()))
        .collect();
    assert_eq!(
        offered,
        vec![
            ("timeline", Some(1), Some(1), "general"),
            ("notifications", None, None, "Inbox"),
            ("network_map", None, None, "Network map"),
            ("settings", None, None, "Settings"),
            ("account_manager", None, None, "Accounts"),
            ("privacy_dashboard", None, None, "Privacy"),
            ("tasks", None, None, "Tasks"),
            ("theme_editor", None, None, "Theme"),
            ("log", None, None, "Log"),
            ("features", None, None, "Labs"),
        ],
        "the room, then each view no panel shows"
    );
    assert!(
        entries
            .iter()
            .all(|e| !e.name.contains('#') && !e.name.contains(':')),
        "no alias or ID: {entries:?}"
    );

    // The filter has the keys: what is typed narrows the list.
    cx.simulate_input("gen");
    let (filter, entries, _) = listing(&workspace, cx);
    assert_eq!(filter, "gen");
    assert_eq!(
        entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
        vec!["general"]
    );

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let (room, kind, room_group, room_index) = focused(&workspace, cx);
    assert_eq!(kind, PanelKind::Timeline(0, RoomKey(1)));
    assert_eq!(
        (room_group, room_index),
        (group, index),
        "the room takes the new tab's place"
    );
    assert_ne!(room, tab);
    let gone = cx.update(|_, cx| workspace.read(cx).layout.facts(tab).is_none());
    assert!(gone, "the new-tab panel is gone");
}

/// A view chosen in a new-tab panel opens in its place: settings, chosen by
/// moving the selection down to it.
#[gpui::test]
fn a_new_tab_opens_the_settings_in_its_place(cx: &mut TestAppContext) {
    let (workspace, cx) = joined(cx);
    cx.dispatch_action(actions::NewTab);
    cx.run_until_parked();
    let (_, _, group, index) = focused(&workspace, cx);
    let (_, entries, _) = listing(&workspace, cx);
    let settings = entries
        .iter()
        .position(|e| e.view == "settings")
        .expect("settings are offered");
    for _ in 0..settings {
        cx.dispatch_action(actions::palette::SelectNext);
    }
    cx.run_until_parked();
    assert_eq!(listing(&workspace, cx).2, Some(settings));
    cx.dispatch_action(actions::palette::Confirm);
    cx.run_until_parked();
    let (_, kind, at, at_index) = focused(&workspace, cx);
    assert_eq!(kind, PanelKind::Settings(SettingsOf::Window));
    assert_eq!((at, at_index), (group, index));

    // Settings are open now, so the next new tab leaves them out.
    cx.dispatch_action(actions::NewTab);
    cx.run_until_parked();
    let (_, entries, _) = listing(&workspace, cx);
    assert!(entries.iter().all(|e| e.view != "settings"), "{entries:?}");
}

/// The split keys put a new-tab panel in the new group (D105), where
/// choosing the room the first group shows makes the deliberate second view
/// of it (D112).
#[gpui::test]
fn a_split_opens_a_new_tab_whose_room_may_be_a_second_view(cx: &mut TestAppContext) {
    let (workspace, cx) = joined(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let first = focused(&workspace, cx);
    assert_eq!(first.1, PanelKind::Timeline(0, RoomKey(1)));
    cx.dispatch_action(actions::SplitDown);
    cx.run_until_parked();
    let new_tab = focused(&workspace, cx);
    assert_eq!(new_tab.1, PanelKind::View(ViewKind::NewTab));
    assert_ne!(new_tab.2, first.2);
    assert_eq!(general_panels(&workspace, cx), 1, "no copy of the room");

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let second = focused(&workspace, cx);
    assert_eq!(second.1, PanelKind::Timeline(0, RoomKey(1)));
    assert_eq!(second.2, new_tab.2, "in the new group");
    assert_ne!(second.0, first.0);
    assert_eq!(general_panels(&workspace, cx), 2, "a second view of it");
}

/// An actor that counts the commands it is given and answers the joined
/// rooms with none.
struct Counting {
    acct: AcctId,
    commands: Arc<AtomicUsize>,
}

impl AccountHandle for Counting {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        self.commands.fetch_add(1, Ordering::SeqCst);
        if let Command::JoinedRooms { done } = command {
            let _answered = done.send(Vec::new());
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A room entry named `name` under key `key`.
fn room(key: u64, name: &str) -> RoomEntry {
    RoomEntry {
        membership: kyubi_matrix::account::rows::Membership::Joined,
        messages: 0,
        notifications: 0,
        room: RoomKey(key),
        name: name.to_owned(),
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
    }
}

/// With two accounts, the entry chosen is the one selected even when the
/// list moves between the selection and `enter` (a room joins ahead of
/// it), the room opens under its own account, and that account's actor
/// alone is asked for it (D11). An entry that is no longer listed is
/// refused rather than another opened in its row.
#[gpui::test]
fn the_selected_entry_opens_under_its_own_account(cx: &mut TestAppContext) {
    let first = Arc::new(AtomicUsize::new(0));
    let second = Arc::new(AtomicUsize::new(0));
    let handles: Vec<Arc<dyn AccountHandle>> = vec![
        Arc::new(Counting {
            acct: AcctId::new_random(),
            commands: Arc::clone(&first),
        }),
        Arc::new(Counting {
            acct: AcctId::new_random(),
            commands: Arc::clone(&second),
        }),
    ];
    let (workspace, cx) = workspace_of(cx, handles);
    workspace.update(cx, |ws, _| {
        if let Some(room) = ws.accounts[1].rooms.get_mut(0) {
            room.name = "random".to_owned();
        }
    });
    cx.dispatch_action(actions::NewTab);
    cx.run_until_parked();
    cx.dispatch_action(actions::palette::SelectNext);
    cx.run_until_parked();
    let (_, entries, selected) = listing(&workspace, cx);
    assert_eq!(selected.map(|i| entries[i].name.as_str()), Some("random"));
    assert_eq!(selected.map(|i| entries[i].account), Some(Some(2)));

    // A room joins the first account ahead of everything listed.
    workspace.update(cx, |ws, cx| {
        ws.accounts[0].rooms.push_front(room(2, "alpha"));
        cx.notify();
    });
    let (_, entries, selected) = listing(&workspace, cx);
    assert_eq!(
        selected.map(|i| entries[i].name.as_str()),
        Some("random"),
        "the selection stays on its entry"
    );

    let (asked_first, asked_second) = (first.load(Ordering::SeqCst), second.load(Ordering::SeqCst));
    cx.dispatch_action(actions::palette::Confirm);
    cx.run_until_parked();
    let (_, kind, _, _) = focused(&workspace, cx);
    assert_eq!(kind, PanelKind::Timeline(1, RoomKey(1)));
    assert_eq!(
        first.load(Ordering::SeqCst),
        asked_first,
        "the other account is not asked"
    );
    assert!(
        second.load(Ordering::SeqCst) > asked_second,
        "the room's own account is asked for it"
    );

    // Select "alpha", then let it leave the list: enter refuses.
    cx.dispatch_action(actions::NewTab);
    cx.run_until_parked();
    let (_, entries, _) = listing(&workspace, cx);
    assert_eq!(entries[0].name, "random", "the room left last is first");
    cx.dispatch_action(actions::palette::SelectNext);
    cx.run_until_parked();
    let (_, entries, selected) = listing(&workspace, cx);
    assert_eq!(selected.map(|i| entries[i].name.as_str()), Some("alpha"));
    workspace.update(cx, |ws, cx| {
        let _gone = ws.accounts[0].rooms.pop_front();
        cx.notify();
    });
    cx.dispatch_action(actions::palette::Confirm);
    cx.run_until_parked();
    let (_, kind, _, _) = focused(&workspace, cx);
    assert_eq!(kind, PanelKind::View(ViewKind::NewTab), "nothing opened");
    let status = cx.update(|_, cx| workspace.read(cx).status.as_ref().map(ToString::to_string));
    assert_eq!(
        status.as_deref(),
        Some("Refused: that entry is no longer listed")
    );
}

/// In a narrow panel the account beside a place gives way before the
/// place's name does, and keeps its swatch and a start.
#[gpui::test]
fn an_account_gives_way_to_a_place_s_name(cx: &mut TestAppContext) {
    let handle = || -> Arc<dyn AccountHandle> {
        Arc::new(Counting {
            acct: AcctId::new_random(),
            commands: Arc::default(),
        })
    };
    let (workspace, cx) = workspace_of(cx, vec![handle(), handle()]);
    workspace.update(cx, |ws, _| {
        ws.accounts[0].marker.tag = Some("the account of the allotment club".to_owned());
        ws.accounts[0].rooms[0].name = "Tools and seeds".to_owned();
    });
    cx.dispatch_action(actions::NewTab);
    let place = Destination::Room(0, RoomKey(1)).name();
    let mut widths = |window: f32| {
        cx.simulate_resize(size(px(window), px(700.)));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let mut of = |part: &str| {
            let name = format!("place-{place}-{part}").leak();
            cx.debug_bounds(name).expect("the room is listed")
        };
        let (name, account) = (of("name"), of("account"));
        assert!(name.right() <= account.left(), "at {window}");
        assert!(account.right() <= px(window), "at {window}");
        (name.size.width, account.size.width)
    };
    let (name, account) = widths(1600.);
    let mut narrowed = false;
    for window in [900., 700., 600., 500., 420.] {
        let now = widths(window);
        assert!(now.1 >= px(56.), "the account keeps a start at {window}");
        assert!(now.0 == name || now.1 <= px(57.), "{now:?} at {window}");
        narrowed |= now.0 == name && now.1 < account;
    }
    assert!(narrowed, "the account gave way and the name did not");
}

/// A new-tab panel brought back by `workspace::ReopenClosed` has its
/// filter made again, and the filter has the keys.
#[gpui::test]
fn a_reopened_new_tab_gives_its_filter_the_keys(cx: &mut TestAppContext) {
    let (workspace, cx) = joined(cx);
    cx.dispatch_action(actions::NewTab);
    cx.run_until_parked();
    cx.dispatch_action(actions::Close);
    cx.run_until_parked();
    cx.dispatch_action(actions::ReopenClosed);
    cx.run_until_parked();
    let (panel, kind, _, _) = focused(&workspace, cx);
    assert_eq!(kind, PanelKind::View(ViewKind::NewTab));
    let filter_focused = cx.update(|window, cx| {
        workspace
            .read(cx)
            .new_tabs
            .keys_handle(panel.raw(), cx)
            .is_some_and(|handle| handle.is_focused(window))
    });
    assert!(filter_focused, "the filter has the keys");
}
