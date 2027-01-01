// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the sidebar of a timeline panel (`room_sidebar.rs`, D610,
//! D611): one of the room's members and threads stands there at a time; a
//! press on a listed thread opens it where the setting says and leaves the
//! list in a wide panel; in a narrow one a list lies over the messages only
//! while it has the keys; and a thread's menu offers what its list's keys
//! do. The threads module's own actions are `kyubi-feature-threads`', so its
//! requests are made as its handlers make them.

use std::sync::{Arc, Mutex, PoisonError};

use eyeball_im::VectorDiff;
use gpui::{Bounds, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext, px, size};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::gate::{GateReason, Resolution, ServerTier};
use kyubi_core::layout::{OpenKind, PanelId, Region};
use kyubi_core::room_sidebar::SidebarList;
use kyubi_core::thread_rules::{Subscription, UnreadCounts};
use kyubi_feature_api::ModuleId;
use kyubi_feature_api::host::{HostError, HostRequest};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::facts::ServerFactsData;
use kyubi_matrix::account::members::MembersCommand;
use kyubi_matrix::account::rows::{Person, RoomKey, UserKey};
use kyubi_matrix::account::threads::{
    Counts, ListUpdate, Paging, ThreadCommand, ThreadEntry, ThreadEvent, ThreadInfo, ThreadKey,
};
use kyubi_matrix::storage::AcctId;

use super::super::context_menu::actions::Subject;
use super::super::members::actions as members;
use super::super::{PanelKind, Workspace};
use super::workspace;
use crate::snapshot::ModelSnap;

const ROOM: RoomKey = RoomKey(1);

/// What the fake heard of the lists: which it was asked for and which it
/// was told to follow no more.
type Heard = Arc<Mutex<Vec<&'static str>>>;

struct Listening {
    acct: AcctId,
    heard: Heard,
}

impl AccountHandle for Listening {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let said = match command {
            Command::Members(MembersCommand::Open { .. }) => "members",
            Command::Members(MembersCommand::Close { .. }) => "no members",
            Command::Threads(ThreadCommand::OpenList { .. }) => "threads",
            Command::Threads(ThreadCommand::CloseList { .. }) => "no threads",
            Command::Threads(ThreadCommand::MarkRead { .. }) => "read",
            _ => return Ok(()),
        };
        let mut heard = self.heard.lock().unwrap_or_else(PoisonError::into_inner);
        heard.push(said);
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// Whether the threads module is on for the account.
fn threads_on(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, on: bool) {
    let resolution = Resolution {
        active: on,
        reason: if on {
            GateReason::Active(ServerTier::Spec)
        } else {
            GateReason::Flag
        },
        tier: ServerTier::Spec,
    };
    workspace.update(cx, |ws, cx| {
        ws.features.set_account_resolutions(
            0,
            ServerFactsData::none(NetworkPolicy::Direct),
            vec![(ModuleId::new("threads"), resolution)],
        );
        cx.notify();
    });
    cx.run_until_parked();
}

/// Room 1's timeline alone in a window `width` wide, without the navigator,
/// through an account that has threads.
fn room(
    cx: &mut TestAppContext,
    width: f32,
) -> (Entity<Workspace>, PanelId, Heard, &mut VisualTestContext) {
    let heard = Heard::default();
    let handle = Arc::new(Listening {
        acct: AcctId::new_random(),
        heard: Arc::clone(&heard),
    });
    let (workspace, cx) = workspace(cx, handle);
    threads_on(&workspace, cx, true);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, ROOM, OpenKind::Target, window, cx);
    });
    cx.dispatch_action(crate::actions::ToggleDock {
        side: crate::actions::Side::Left,
    });
    resize(cx, width);
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    (workspace, panel, heard, cx)
}

fn resize(cx: &mut VisualTestContext, width: f32) {
    cx.simulate_resize(size(px(width), px(700.)));
    cx.run_until_parked();
}

/// What the module's handler asks for `panel`.
fn ask(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    panel: PanelId,
    request: HostRequest,
) -> Result<(), HostError> {
    let answer = workspace.update_in(cx, |ws, window, cx| {
        ws.host_request(request, panel.raw(), window, cx)
    });
    cx.run_until_parked();
    answer
}

fn thread(key: u64, subscription: Subscription, messages: u64) -> ThreadEntry {
    ThreadEntry {
        thread: ThreadKey(key),
        root: Person {
            user: UserKey(9),
            name: "Carol".to_owned(),
            id: Some("@carol:example.org".to_owned()),
            face: Face::default(),
        },
        root_body: format!("root {key}"),
        latest: None,
        latest_body: None,
        replies: 1,
        last_activity: 0,
        info: ThreadInfo {
            subscription,
            participated: true,
            mentioned: false,
            counts: Counts {
                unread: UnreadCounts {
                    messages,
                    notifications: 0,
                    mentions: 0,
                },
                everyone: 0,
            },
        },
    }
}

/// The room's threads 1 (followed, unread) and 2 (not followed, read)
/// arrive.
fn threads_arrive(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let entries = [
        thread(1, Subscription::Subscribed, 2),
        thread(2, Subscription::Unsubscribed, 0),
    ];
    let values = entries.into_iter().collect();
    for update in [
        ListUpdate::Entries(vec![VectorDiff::Append { values }]),
        ListUpdate::Paging(Paging::Idle { end: true }),
    ] {
        let event = ThreadEvent::List { room: ROOM, update };
        workspace.update(cx, |ws, cx| {
            ws.threads.apply(0, event);
            ws.data_revision += 1;
            cx.notify();
        });
    }
    cx.run_until_parked();
}

/// Where the members and the threads at the side of `panel` are drawn.
fn drawn(
    cx: &mut VisualTestContext,
    panel: PanelId,
) -> (Option<Bounds<Pixels>>, Option<Bounds<Pixels>>) {
    let mut at = |list: &str| cx.debug_bounds(format!("{list}-{}-sidebar", panel.raw()).leak());
    (at("members"), at("threads"))
}

/// Which list is drawn, as the header's buttons and the snapshot have it.
fn listed(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    panel: PanelId,
) -> Option<SidebarList> {
    let (members, threads) = drawn(cx, panel);
    let list = match (members, threads) {
        (Some(_), Some(_)) => panic!("both lists are drawn"),
        (Some(_), None) => Some(SidebarList::Members),
        (None, Some(_)) => Some(SidebarList::Threads),
        (None, None) => None,
    };
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        for button in [SidebarList::Members, SidebarList::Threads] {
            assert_eq!(ws.sidebar_on(panel.raw(), button), list == Some(button));
        }
        let Some(ModelSnap::Timeline {
            members, threads, ..
        }) = ws.panel_model(panel, cx)
        else {
            panic!("no timeline");
        };
        assert_eq!(members.is_some(), list == Some(SidebarList::Members));
        assert_eq!(threads.is_some(), list == Some(SidebarList::Threads));
    });
    list
}

fn click(cx: &mut VisualTestContext, name: String) {
    let at = cx.debug_bounds(name.leak()).expect("it is drawn").center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
}

/// The threads take the members' place and the members the threads', each
/// is asked for as it comes and let go as it leaves, and a second press
/// hides the one there.
#[gpui::test]
fn one_list_stands_beside_the_messages(cx: &mut TestAppContext) {
    let (workspace, panel, heard, cx) = room(cx, 1000.);
    let toggle = HostRequest::ToggleThreadSidebar;
    cx.dispatch_action(members::ToggleMembers);
    cx.run_until_parked();
    assert_eq!(listed(&workspace, cx, panel), Some(SidebarList::Members));
    assert_eq!(ask(&workspace, cx, panel, toggle), Ok(()));
    assert_eq!(listed(&workspace, cx, panel), Some(SidebarList::Threads));
    click(cx, format!("kyubi.panel.timeline.{}.members", panel.raw()));
    assert_eq!(listed(&workspace, cx, panel), Some(SidebarList::Members));
    assert_eq!(ask(&workspace, cx, panel, toggle), Ok(()));
    assert_eq!(ask(&workspace, cx, panel, toggle), Ok(()));
    assert_eq!(listed(&workspace, cx, panel), None);
    let heard = heard.lock().expect("not poisoned").join(", ");
    assert_eq!(
        heard,
        "members, threads, no members, members, no threads, threads, no members, no threads"
    );
}

/// A list shown or hidden from the composer, by the palette or a key of the
/// user's, leaves the keys there.
#[gpui::test]
fn a_list_comes_and_goes_beside_the_composer(cx: &mut TestAppContext) {
    let (workspace, panel, _heard, cx) = room(cx, 1000.);
    workspace.update_in(cx, Workspace::focus_composer);
    let writing = |cx: &mut VisualTestContext| {
        workspace.update_in(cx, |ws, window, cx| ws.composer_has_keys(panel, window, cx))
    };
    assert!(writing(cx));
    for _ in 0..2 {
        cx.dispatch_action(members::ToggleMembers);
        cx.run_until_parked();
        assert!(writing(cx));
    }
}

/// The keys go to the threads, on the first one, move there, open one
/// beside the timeline and are then the thread's; the list stays and marks
/// the open thread. From the thread they go back to it in the list.
#[gpui::test]
fn the_keys_open_a_thread_from_the_list(cx: &mut TestAppContext) {
    let (workspace, panel, heard, cx) = room(cx, 1800.);
    let toggle = HostRequest::ToggleThreadSidebar;
    assert_eq!(ask(&workspace, cx, panel, toggle), Ok(()));
    threads_arrive(&workspace, cx);
    let active =
        |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).active_list(panel.raw()));
    let selected = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).threads.selected_entry(panel.raw()))
    };
    let focused = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            ws.panel_kind(ws.layout.focused_panel())
        })
    };
    assert_eq!(active(cx), None, "the button gives no keys");
    // Without them a request is the timeline's, whose message is selected.
    let next = HostRequest::SelectNextThread;
    assert_eq!(ask(&workspace, cx, panel, next), Err(HostError::NotHere));
    let focus = HostRequest::FocusThreadSidebar;
    assert_eq!(ask(&workspace, cx, panel, focus), Ok(()));
    assert_eq!(active(cx), Some(SidebarList::Threads));
    assert_eq!(selected(cx), Some(ThreadKey(1)));
    let read = HostRequest::MarkThreadRead;
    assert_eq!(ask(&workspace, cx, panel, read), Ok(()));
    assert_eq!(heard.lock().expect("not poisoned").last(), Some(&"read"));
    assert_eq!(ask(&workspace, cx, panel, next), Ok(()));
    assert_eq!(selected(cx), Some(ThreadKey(2)));
    let open = HostRequest::OpenThread;
    assert_eq!(ask(&workspace, cx, panel, open), Ok(()));
    assert_eq!(focused(cx), PanelKind::Thread(0, ROOM, ThreadKey(2)));
    assert_eq!(active(cx), None);
    assert_eq!(listed(&workspace, cx, panel), Some(SidebarList::Threads));
    let open = cx.update(|_, cx| {
        let model = workspace.read(cx).thread_list_model(panel, 0, ROOM);
        let Some(ModelSnap::ThreadList { entries, .. }) = model else {
            panic!("no list");
        };
        entries.iter().map(|e| e.open).collect::<Vec<_>>()
    });
    assert_eq!(open, [false, true]);
    let from = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    assert_eq!(ask(&workspace, cx, from, focus), Ok(()));
    assert_eq!(focused(cx), PanelKind::Timeline(0, ROOM));
    assert_eq!(active(cx), Some(SidebarList::Threads));
    cx.dispatch_action(members::LeaveSidebar);
    cx.run_until_parked();
    assert_eq!(active(cx), None);
    assert_eq!(listed(&workspace, cx, panel), Some(SidebarList::Threads));
}

/// The panel with the keys, which is the thread's just opened.
fn focused(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelId {
    cx.update(|_, cx| workspace.read(cx).layout.focused_panel())
}

/// How wide the part of `panel` is that `name` and its number draw.
fn width(cx: &mut VisualTestContext, name: &str, panel: PanelId) -> f32 {
    let at = cx.debug_bounds(format!("{name}-{}", panel.raw()).leak());
    at.expect("it is drawn").size.width.into()
}

/// A thread's new split leaves the list beside the room's messages where
/// the thread gets a width to read it at, and halves the room where it does
/// not (D613). A second thread takes the first one's place and moves
/// nothing.
#[gpui::test]
fn a_threads_split_keeps_the_list_where_it_can(cx: &mut TestAppContext) {
    let (workspace, panel, _heard, cx) = room(cx, 1000.);
    let toggle = HostRequest::ToggleThreadSidebar;
    assert_eq!(ask(&workspace, cx, panel, toggle), Ok(()));
    threads_arrive(&workspace, cx);
    for key in [1, 2] {
        click(cx, format!("thread-entry-{}-{key}", panel.raw()));
        let thread = focused(&workspace, cx);
        assert_eq!(listed(&workspace, cx, panel), Some(SidebarList::Threads));
        let wide = width(cx, "header", thread);
        assert!((300. ..=430.).contains(&wide), "{wide}");
    }
    let (workspace, panel, _heard, cx) = room(cx, 860.);
    assert_eq!(ask(&workspace, cx, panel, toggle), Ok(()));
    threads_arrive(&workspace, cx);
    click(cx, format!("thread-entry-{}-1", panel.raw()));
    assert_eq!(listed(&workspace, cx, panel), None);
    let thread = focused(&workspace, cx);
    let (left, right) = (width(cx, "rows", panel), width(cx, "header", thread));
    assert!((left - right).abs() < 4., "{left} and {right}");
}

/// A zoomed room is drawn at a width it has not got once its thread opens
/// beside it, so that split is halved.
#[gpui::test]
fn a_thread_from_a_zoomed_room_halves_it(cx: &mut TestAppContext) {
    let (workspace, panel, _heard, cx) = room(cx, 1000.);
    cx.dispatch_action(crate::actions::ToggleZoom);
    cx.run_until_parked();
    let toggle = HostRequest::ToggleThreadSidebar;
    assert_eq!(ask(&workspace, cx, panel, toggle), Ok(()));
    threads_arrive(&workspace, cx);
    assert_eq!(listed(&workspace, cx, panel), Some(SidebarList::Threads));
    click(cx, format!("thread-entry-{}-1", panel.raw()));
    let thread = focused(&workspace, cx);
    let (left, right) = (width(cx, "rows", panel), width(cx, "header", thread));
    assert!((left - right).abs() < 4., "{left} and {right}");
}

/// Where the centre is split, a thread opens in the split that is there, by a
/// click in the list and by `enter` on it alike, and no width changes (D615).
#[gpui::test]
fn a_thread_opens_in_the_split_that_is_there(cx: &mut TestAppContext) {
    for by_key in [false, true] {
        let (workspace, panel, _heard, cx) = room(cx, 1200.);
        cx.dispatch_action(crate::actions::SplitRight);
        cx.run_until_parked();
        let beside = focused(&workspace, cx);
        cx.dispatch_action(crate::actions::ActivatePanel { panel: panel.raw() });
        cx.run_until_parked();
        let toggle = HostRequest::ToggleThreadSidebar;
        assert_eq!(ask(&workspace, cx, panel, toggle), Ok(()));
        threads_arrive(&workspace, cx);
        let groups = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let layout = &workspace.read(cx).layout;
                layout.reading_order(Region::Centre)
            })
        };
        let (before, wide) = (groups(cx), width(cx, "rows", panel));
        assert_eq!(before.len(), 2);
        for key in [1, 2] {
            if by_key {
                let focus = HostRequest::FocusThreadSidebar;
                cx.dispatch_action(crate::actions::ActivatePanel { panel: panel.raw() });
                cx.run_until_parked();
                assert_eq!(ask(&workspace, cx, panel, focus), Ok(()));
                if key == 2 {
                    let next = HostRequest::SelectNextThread;
                    assert_eq!(ask(&workspace, cx, panel, next), Ok(()));
                }
                let open = HostRequest::OpenThread;
                assert_eq!(ask(&workspace, cx, panel, open), Ok(()));
            } else {
                click(cx, format!("thread-entry-{}-{key}", panel.raw()));
            }
            let thread = focused(&workspace, cx);
            cx.update(|_, cx| {
                let ws = workspace.read(cx);
                assert_eq!(
                    ws.panel_kind(thread),
                    PanelKind::Thread(0, ROOM, ThreadKey(key))
                );
                assert_eq!(ws.layout.group_of(thread), Some(before[1]));
            });
            assert_eq!(groups(cx), before);
            let now = width(cx, "rows", panel);
            assert!((now - wide).abs() < 1., "{wide} and then {now}");
        }
        let panels = cx.update(|_, cx| workspace.read(cx).layout.panels());
        assert!(panels.contains(&beside), "what stood there keeps its tab");
    }
}

/// A thread has one head, in its panel's header or, where tabs take that
/// one's place, under them; its tab and its label say which thread it is;
/// and the status bar names the list that has the keys (D612).
#[gpui::test]
fn a_thread_has_one_head_and_a_name_of_its_own(cx: &mut TestAppContext) {
    let (workspace, panel, _heard, cx) = room(cx, 1000.);
    let toggle = HostRequest::ToggleThreadSidebar;
    assert_eq!(ask(&workspace, cx, panel, toggle), Ok(()));
    threads_arrive(&workspace, cx);
    let named = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).focused_view_title(panel))
    };
    assert_eq!(named(cx), "Timeline");
    let focus = HostRequest::FocusThreadSidebar;
    assert_eq!(ask(&workspace, cx, panel, focus), Ok(()));
    assert_eq!(named(cx), "Threads");
    click(cx, format!("thread-entry-{}-2", panel.raw()));
    assert_eq!(named(cx), "Timeline");
    let thread = focused(&workspace, cx);
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        assert_eq!(ws.tab_title(thread), "Thread · root 2");
        assert!(ws.marked_title(thread).ends_with(": root 2"));
        assert!(ws.is_headed(thread));
    });
    let head = |cx: &mut VisualTestContext, thread: PanelId| {
        let at = cx.debug_bounds(format!("thread-header-{}", thread.raw()).leak());
        at.expect("the thread has a head").origin.y
    };
    let in_header = head(cx, thread);
    let other = HostRequest::OpenThreadElsewhere;
    assert_eq!(ask(&workspace, cx, thread, focus), Ok(()));
    let first = HostRequest::SelectPrevThread;
    assert_eq!(ask(&workspace, cx, panel, first), Ok(()));
    assert_eq!(ask(&workspace, cx, panel, other), Ok(()));
    let tab = focused(&workspace, cx);
    assert_ne!(tab, thread);
    assert!(!cx.update(|_, cx| workspace.read(cx).is_headed(tab)));
    assert!(head(cx, tab) > in_header);
}

/// Where the panel has no room for both, a list lies over the messages from
/// the press that shows it to the one that hides it, or until a thread is
/// opened from it; one shown while there was room comes back with it.
#[gpui::test]
fn a_narrow_panel_shows_a_list_while_it_is_used(cx: &mut TestAppContext) {
    let (workspace, panel, _heard, cx) = room(cx, 420.);
    let button = format!("kyubi.panel.timeline.{}.members", panel.raw());
    let rows = format!("rows-{}", panel.raw());
    let messages = |cx: &mut VisualTestContext| {
        let rows = cx.debug_bounds(rows.clone().leak());
        rows.expect("the messages are drawn")
    };
    let alone = messages(cx);
    click(cx, button.clone());
    assert_eq!(listed(&workspace, cx, panel), Some(SidebarList::Members));
    assert_eq!(messages(cx), alone, "it lies over them");
    click(cx, button.clone());
    assert_eq!(listed(&workspace, cx, panel), None, "the button hides it");
    click(cx, button);
    assert_eq!(listed(&workspace, cx, panel), Some(SidebarList::Members));
    // A press on the messages takes the keys, and the list goes.
    cx.simulate_click(
        alone.origin + gpui::point(px(5.), px(5.)),
        Modifiers::default(),
    );
    cx.run_until_parked();
    assert_eq!(listed(&workspace, cx, panel), None);
    resize(cx, 900.);
    assert_eq!(listed(&workspace, cx, panel), Some(SidebarList::Members));
    resize(cx, 420.);
    let toggle = HostRequest::ToggleThreadSidebar;
    assert_eq!(ask(&workspace, cx, panel, toggle), Ok(()));
    threads_arrive(&workspace, cx);
    assert_eq!(listed(&workspace, cx, panel), Some(SidebarList::Threads));
    click(cx, format!("thread-entry-{}-1", panel.raw()));
    assert_eq!(
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            ws.panel_kind(ws.layout.focused_panel())
        }),
        PanelKind::Thread(0, ROOM, ThreadKey(1))
    );
    assert_eq!(listed(&workspace, cx, panel), None);
}

/// A thread's menu says what fits it, and a right click selects it.
#[gpui::test]
fn a_listed_thread_has_a_menu(cx: &mut TestAppContext) {
    let (workspace, panel, _heard, cx) = room(cx, 1000.);
    let toggle = HostRequest::ToggleThreadSidebar;
    assert_eq!(ask(&workspace, cx, panel, toggle), Ok(()));
    threads_arrive(&workspace, cx);
    let at = cx
        .debug_bounds(format!("thread-entry-{}-2", panel.raw()).leak())
        .expect("it is listed")
        .center();
    cx.simulate_mouse_down(at, gpui::MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let selected = ws.threads.selected_entry(panel.raw());
        assert_eq!(selected, Some(ThreadKey(2)));
        assert_eq!(ws.active_list(panel.raw()), Some(SidebarList::Threads));
    });
    // One that is gone has none.
    let gone = Subject::Thread {
        panel: panel.raw(),
        thread: 7,
    };
    let items = workspace.update_in(cx, |ws, window, cx| ws.menu_entries(&gone, window, cx));
    assert_eq!(items.len(), 0);
}

/// While the module is off its list is not drawn and has no keys; it comes
/// back with the module.
#[gpui::test]
fn the_threads_go_with_their_module(cx: &mut TestAppContext) {
    let (workspace, panel, _heard, cx) = room(cx, 1000.);
    let focus = HostRequest::FocusThreadSidebar;
    assert_eq!(ask(&workspace, cx, panel, focus), Ok(()));
    threads_on(&workspace, cx, false);
    assert_eq!(listed(&workspace, cx, panel), None);
    cx.update(|_, cx| assert_eq!(workspace.read(cx).active_list(panel.raw()), None));
    threads_on(&workspace, cx, true);
    assert_eq!(listed(&workspace, cx, panel), Some(SidebarList::Threads));
}
