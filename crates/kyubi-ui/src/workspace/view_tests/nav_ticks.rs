// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of selecting several rooms and spaces in the navigator (D1010)
//! and of leaving them: by the mouse alone, by the keys alone, what the
//! browsed account, the tab and the filter do to the ticks, that leaving
//! asks first about exactly the rooms it lists, and which rooms marking read
//! is about. Which rows a step ticks is
//! the core's (`kyubi_core::ticks`), proved there.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use kyubi_core::membership::{LeaveNotice, Return};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, Tab};
use kyubi_matrix::account::mark_read::{MarkRead, Marked, NotRead};
use kyubi_matrix::account::membership::{ChangeMembership, MembershipAsk, MembershipChange};
use kyubi_matrix::account::notify::ReadPart;
use kyubi_matrix::account::rows::{Membership, RoomKey};
use kyubi_matrix::storage::AcctId;

use super::super::context_menu_tests::{bounds, click, drawn, entries as menu, pick, right_click};
use super::super::{PanelKind, Workspace};
use super::moderation::press;
use super::navigator::{browsing, fill};
use super::workspace_of;
use crate::accounts::navigator as nav;
use crate::snapshot::ModelSnap;
use crate::views::ViewKind;
use crate::workspace::{RoomsSnap, room_commands_actions as rooms};

/// The rooms the account was asked to leave, and whether the user had agreed.
type Leaves = Arc<Mutex<Vec<(u64, bool)>>>;

/// The receipts the account was asked for, oldest first.
type Marks = Arc<Mutex<Vec<MarkRead>>>;

struct Leaving {
    acct: AcctId,
    leaves: Leaves,
    marks: Marks,
}

impl AccountHandle for Leaving {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::MarkRead(mark) = command {
            let Ok(mut marks) = self.marks.lock() else {
                return Err(ActorGone);
            };
            marks.push(mark);
        } else if let Command::ChangeMembership(ChangeMembership {
            room,
            ask: MembershipAsk::Leave,
            confirmed,
            done,
            ..
        }) = command
        {
            let Ok(mut leaves) = self.leaves.lock() else {
                return Err(ActorGone);
            };
            leaves.push((room.0, confirmed));
            let _answered = done.send(Ok(if confirmed {
                MembershipChange::Left
            } else {
                MembershipChange::Asks {
                    notice: LeaveNotice {
                        again: Return::ByInvitation,
                        empties: false,
                        last_manager: false,
                    },
                    members_known: true,
                }
            }));
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// The navigator on the space "work", with the keys, and what is left.
fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext, Leaves) {
    let (workspace, cx, leaves, _) = opened(cx);
    (workspace, cx, leaves)
}

/// The same, with the receipts it is asked for.
fn opened(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext, Leaves, Marks) {
    let (handle, leaves, marks) = leaving();
    let (workspace, cx) = browsing(cx, handle);
    (workspace, cx, leaves, marks)
}

/// An account that keeps what it is asked for.
fn leaving() -> (Arc<Leaving>, Leaves, Marks) {
    let (leaves, marks) = (Leaves::default(), Marks::default());
    let handle = Arc::new(Leaving {
        acct: AcctId::new_random(),
        leaves: Arc::clone(&leaves),
        marks: Arc::clone(&marks),
    });
    (handle, leaves, marks)
}

fn heard(leaves: &Leaves) -> Vec<(u64, bool)> {
    leaves.lock().expect("one test").clone()
}

/// The navigator's ticked rows, its ticked tabs, and its selected row.
fn ticked(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (Vec<u64>, Vec<String>, Option<u64>) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws
            .layout
            .find(ViewKind::Navigator.key())
            .expect("it is open");
        match ws.panel_model(panel, cx) {
            Some(ModelSnap::Navigator { entries, tabs, .. }) => (
                // A room under two subspaces has two rows and one tick.
                entries
                    .iter()
                    .filter(|e| e.marked)
                    .map(|e| e.room)
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect(),
                tabs.into_iter()
                    .filter(|t| t.marked)
                    .map(|t| t.key)
                    .collect(),
                entries.iter().find(|e| e.selected).map(|e| e.room),
            ),
            _ => panic!("the navigator has a model"),
        }
    })
}

/// The question about several rooms, in the navigator.
fn question(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<RoomsSnap> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws
            .layout
            .find(ViewKind::Navigator.key())
            .expect("it is open");
        match ws.panel_model(panel, cx) {
            Some(ModelSnap::Navigator { rooms, .. }) => rooms,
            _ => panic!("the navigator has a model"),
        }
    })
}

/// What a screen reader is given of a new frame.
fn tree(cx: &mut VisualTestContext) -> String {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, _| window.debug_a11y_tree_json())
        .expect("a frame is drawn")
}

/// The IDs of the rows drawn, in order.
fn rows(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| {
        let drawn = crate::a11y::Pressables::drawn(window, cx);
        drawn
            .iter()
            .map(|d| d.id.to_string())
            .filter(|id| id.starts_with("kyubi.panel.navigator.") && id.contains(".entry."))
            .collect()
    })
}

/// The middle of the row at `row`, from 1.
fn row(cx: &mut VisualTestContext, row: usize) -> gpui::Point<gpui::Pixels> {
    let id = rows(cx).swap_remove(row - 1);
    drawn(cx, &id, "")
}

/// The middle of its box.
fn tick_of(cx: &mut VisualTestContext, row: usize) -> gpui::Point<gpui::Pixels> {
    let id = rows(cx).swap_remove(row - 1);
    bounds(cx, &format!("{id}.tick")).center()
}

/// By the keys alone: `x` ticks and stays, `shift-j` draws on, the bar and
/// the reader say how many, and `escape` clears.
#[gpui::test]
fn rooms_are_ticked_by_the_keys(cx: &mut TestAppContext) {
    let (workspace, cx, _) = open(cx);
    press(cx, "g g x");
    assert_eq!(ticked(&workspace, cx), (vec![1], vec![], Some(1)));
    press(cx, "shift-j shift-j");
    let (rows, _, at) = ticked(&workspace, cx);
    assert_eq!(rows.len(), 3);
    assert_eq!(at, rows.last().copied());
    let said = tree(cx);
    assert!(said.contains("3 selected"), "the bar counts them: {said}");
    assert!(said.contains(", ticked\""), "a reader hears of the row");
    press(cx, "shift-k");
    assert_eq!(ticked(&workspace, cx).0.len(), 2, "back over the last one");
    press(cx, "escape");
    assert_eq!(ticked(&workspace, cx).0, Vec::<u64>::new());
    press(cx, "secondary-a");
    let all = ticked(&workspace, cx).0;
    assert!(all.len() > 3, "every row: {all:?}");
    press(cx, "u");
    assert_eq!(ticked(&workspace, cx).0, Vec::<u64>::new());
}

/// By the mouse alone: a click on the box ticks and opens nothing, `ctrl`
/// and `shift` do as in any list, a plain click still opens, and a click on
/// a space's tab with `ctrl` ticks that space.
#[gpui::test]
fn rooms_are_ticked_by_the_mouse(cx: &mut TestAppContext) {
    let (workspace, cx, _) = open(cx);
    let reading = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            matches!(
                ws.panel_kind(ws.layout.focused_panel()),
                PanelKind::Timeline(0, RoomKey(1))
            )
        })
    };
    let first = tick_of(cx, 1);
    click(cx, first);
    assert_eq!(ticked(&workspace, cx).0, [1]);
    let third = tick_of(cx, 3);
    cx.simulate_click(third, Modifiers::shift());
    cx.run_until_parked();
    assert_eq!(ticked(&workspace, cx).0.len(), 3);
    let second = row(cx, 2);
    let secondary = cx.update(|_, cx| Modifiers::secondary_key(cx));
    cx.simulate_click(second, secondary);
    cx.run_until_parked();
    assert_eq!(ticked(&workspace, cx).0.len(), 2);
    assert!(!reading(cx), "ticking opened nothing");
    let tab = drawn(cx, "kyubi.panel.navigator.", ".tab.10");
    cx.simulate_click(tab, secondary);
    cx.run_until_parked();
    assert_eq!(ticked(&workspace, cx).1, ["10"]);
    assert!(tree(cx).contains("work, ticked"));
    press(cx, "shift-x");
    assert_eq!(ticked(&workspace, cx).1, Vec::<String>::new());
    press(cx, "shift-x");
    let clear = drawn(cx, "kyubi.panel.navigator.", ".ticked.clear");
    click(cx, clear);
    assert_eq!(ticked(&workspace, cx).1, Vec::<String>::new());
    let first = row(cx, 1);
    click(cx, first);
    assert!(reading(cx), "a plain click opens the room");
}

/// The ticks stay while another tab or a filter is looked at, and count as
/// not listed; a space's rooms are ticked with its subspaces', and the space
/// is not; another account has none of them.
#[gpui::test]
fn ticks_are_the_accounts(cx: &mut TestAppContext) {
    let (workspace, cx, _) = open(cx);
    cx.dispatch_action(nav::MarkSpaceRooms);
    cx.run_until_parked();
    let mut rows = ticked(&workspace, cx).0;
    rows.sort_unstable();
    rows.dedup();
    let acts = |cx: &mut VisualTestContext| {
        let mut all = cx.update(|_, cx| workspace.read(cx).entries_acted_on());
        all.sort_unstable();
        all
    };
    let every = [1, 21, 22, 23].map(RoomKey);
    assert_eq!(acts(cx), every, "of the subspaces too, each once");
    assert!(rows.iter().all(|room| every.contains(&RoomKey(*room))));
    workspace.update(cx, |ws, cx| ws.browse_tab(Tab::Outside, cx));
    fill(&workspace, cx);
    assert_eq!(ticked(&workspace, cx).0, Vec::<u64>::new());
    assert_eq!(acts(cx), every, "still ticked");
    assert!(tree(cx).contains("4 selected, 4 hidden"));

    // A room the account no longer has loses its tick.
    workspace.update(cx, |ws, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            model.rooms.retain(|e| e.room.0 != 23);
        }
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(acts(cx), [1, 21, 22].map(RoomKey));
    workspace.update(cx, |ws, cx| {
        ws.nav.account = 1;
        ws.settle_nav_ticks();
        ws.nav.account = 0;
        ws.settle_nav_ticks();
        cx.notify();
    });
    cx.run_until_parked();
    assert!(!workspace.read_with(cx, |ws, _| ws.entries_ticked()));
}

/// Leaving several asks first, lists every one with what is lost, and goes
/// to the homeserver only for those still ticked when the user agrees.
/// Closing the question keeps the selection.
#[gpui::test]
fn several_rooms_are_left_after_the_question(cx: &mut TestAppContext) {
    let (workspace, cx, leaves) = open(cx);
    cx.dispatch_action(nav::MarkSpaceRooms);
    cx.run_until_parked();
    let leave = drawn(cx, "kyubi.panel.navigator.", ".ticked.leave");
    click(cx, leave);
    let asked = question(&workspace, cx).expect("the user is asked");
    assert_eq!((asked.act, asked.stage), ("leave", "asked"));
    assert_eq!(asked.rooms, ["warned"; 4]);
    assert!(heard(&leaves).iter().all(|(_, agreed)| !agreed));
    press(cx, "escape");
    assert!(question(&workspace, cx).is_none());
    assert_eq!(
        cx.update(|_, cx| workspace.read(cx).entries_acted_on().len()),
        4,
        "closing it loses nothing"
    );

    cx.dispatch_action(crate::workspace::membership_actions::Leave);
    cx.run_until_parked();
    // Leave the second out, by the keys.
    press(cx, "j x");
    let asked = question(&workspace, cx).expect("the user is asked");
    assert_eq!((asked.left_out, asked.selected), (vec![2], Some(2)));
    let out = heard(&leaves).last().map(|(room, _)| *room);
    cx.dispatch_action(rooms::MarkRoom { room: 4 });
    cx.run_until_parked();
    assert!(tree(cx).contains("Leave 2 rooms?"));
    press(cx, "escape shift-x");
    cx.dispatch_action(crate::workspace::membership_actions::Leave);
    cx.run_until_parked();
    assert!(tree(cx).contains("Leave 4 rooms and 1 space?"));
    press(cx, "escape shift-x");
    cx.dispatch_action(crate::workspace::membership_actions::Leave);
    cx.run_until_parked();
    press(cx, "j x j j x");
    press(cx, "y");
    let gone: Vec<u64> = heard(&leaves)
        .into_iter()
        .filter(|(_, agreed)| *agreed)
        .map(|(room, _)| room)
        .collect();
    assert_eq!(gone.len(), 2);
    assert!(!gone.contains(&out.expect("the last one asked about")));
    assert!(question(&workspace, cx).is_none());
    assert!(!workspace.read_with(cx, |ws, _| ws.entries_ticked()));
    let tasks = workspace.read_with(cx, |ws, _| ws.tasks_snap().tasks.len());
    assert_eq!(tasks, 1, "it went on as a background task");
}

/// The menu of a ticked row is about all of them, and that of another row
/// about it alone.
#[gpui::test]
fn a_menu_is_about_the_ticked_rooms_or_its_own(cx: &mut TestAppContext) {
    let (workspace, cx, leaves) = open(cx);
    press(cx, "g g x shift-j");
    let ticks = ticked(&workspace, cx).0;
    let first = row(cx, 1);
    right_click(cx, first);
    assert!(menu(&workspace, cx).contains(&"unmark"));
    pick(cx, "leave");
    assert_eq!(question(&workspace, cx).expect("it asks").rooms.len(), 2);
    press(cx, "escape");
    let asked = heard(&leaves).len();
    let last = row(cx, ticks.len() + 1);
    right_click(cx, last);
    let offered = menu(&workspace, cx);
    assert!(!offered.contains(&"unmark"), "of its own row: {offered:?}");
    pick(cx, "mark");
    assert_eq!(ticked(&workspace, cx).0.len(), 3);
    assert_eq!(heard(&leaves).len(), asked);
}

/// Gives rooms of the first account so many unread messages, and has it
/// invited to `invited`.
fn unread(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    counts: &[(u64, u64)],
    invited: u64,
) {
    workspace.update(cx, |ws, cx| {
        let model = ws.accounts.get_mut(0).expect("the first");
        let mut rooms: Vec<_> = model.rooms.iter().cloned().collect();
        for room in &mut rooms {
            let count = counts.iter().find(|(of, _)| *of == room.room.0);
            room.messages = count.map_or(0, |(_, n)| *n);
            if room.room.0 == invited {
                room.membership = Membership::Invited;
            }
        }
        model.rooms = rooms.into_iter().collect();
        cx.notify();
    });
    cx.run_until_parked();
}

/// Answers for one room of `mark`.
fn answer(mark: &MarkRead, room: u64, read: bool, cx: &mut VisualTestContext) {
    let marked = Marked {
        room: RoomKey(room),
        read: if read {
            Ok(vec![(ReadPart::Whole, u64::MAX)])
        } else {
            Err(NotRead::Failed)
        },
    };
    mark.done.send(marked).expect("it is awaited");
    cx.run_until_parked();
}

/// Marking several read is one run, as in the inbox (D1082), about those
/// with something unread: no invitation, and none that is read. It says of
/// how many it failed, and each room can be asked for again after it.
#[gpui::test]
fn several_rooms_are_marked_read_together(cx: &mut TestAppContext) {
    let (workspace, cx, _, marks) = opened(cx);
    unread(&workspace, cx, &[(1, 2), (21, 1), (22, 0), (23, 3)], 23);
    cx.dispatch_action(nav::MarkSpaceRooms);
    cx.run_until_parked();
    let read = drawn(cx, "kyubi.panel.navigator.", ".ticked.read");
    click(cx, read);
    let mark = marks.lock().expect("one test").pop().expect("it asks");
    let rooms: Vec<u64> = mark.rooms.iter().map(|room| room.room.0).collect();
    assert_eq!(
        rooms.iter().copied().collect::<BTreeSet<_>>(),
        [1, 21].into()
    );
    assert!(mark.stop.is_some(), "it can be stopped");
    answer(&mark, rooms[0], false, cx);
    answer(&mark, rooms[1], true, cx);
    drop(mark);
    cx.run_until_parked();
    let said = workspace.read_with(cx, |ws, _| ws.status.clone().map(|s| s.text().to_string()));
    assert_eq!(said.as_deref(), Some("1 room could not be marked read"));
    assert!(
        workspace.read_with(cx, |ws, _| !ws.inbox.is_marking((0, RoomKey(1)))
            && !ws.inbox.is_marking((0, RoomKey(21)))),
        "both can be asked for again"
    );
}

/// Marking read says why it does nothing: for rooms that are read, for
/// spaces, for ticked rooms that all went, and for a list that moved under
/// the selection, since a receipt cannot be taken back.
#[gpui::test]
fn marking_read_is_refused_where_it_would_surprise(cx: &mut TestAppContext) {
    let (workspace, cx, _, marks) = opened(cx);
    let refused = |cx: &mut VisualTestContext, why: &str| {
        cx.dispatch_action(nav::ReadMarked);
        cx.run_until_parked();
        let said = workspace.read_with(cx, |ws, _| ws.status.clone().map(|s| s.text().to_string()));
        assert!(said.as_deref().is_some_and(|s| s.contains(why)), "{said:?}");
        assert!(marks.lock().expect("one test").is_empty());
    };
    unread(&workspace, cx, &[], 0);
    press(cx, "g g");
    refused(cx, "nothing unread");
    unread(&workspace, cx, &[(1, 1), (21, 1)], 0);
    workspace.update(cx, |ws, _| ws.navigator.strayed = true);
    refused(cx, "the list has moved");
    press(cx, "shift-x");
    refused(cx, "no room is selected");
    assert!(!tree(cx).contains("Mark read"), "spaces have none to read");
    press(cx, "shift-x g g x");
    workspace.update(cx, |ws, cx| {
        let model = ws.accounts.get_mut(0).expect("the first");
        model.rooms.retain(|e| e.room.0 != 1);
        cx.notify();
    });
    cx.run_until_parked();
    refused(cx, "no room is selected");
}

/// The ticked rooms open in a tab each, spaces do not, and the ticks go.
#[gpui::test]
fn ticked_rooms_open_in_tabs(cx: &mut TestAppContext) {
    let (workspace, cx, _) = open(cx);
    press(cx, "g g x shift-j");
    assert_eq!(ticked(&workspace, cx).0, [1, 11]);
    press(cx, "j x");
    let opens = drawn(cx, "kyubi.panel.navigator.", ".ticked.open");
    assert!(tree(cx).contains("Open in tabs (2 rooms)"));
    click(cx, opens);
    let mut open: Vec<u64> = workspace.read_with(cx, |ws, _| {
        let panels = ws.layout.panels().into_iter();
        panels
            .filter_map(|panel| match ws.panel_kind(panel) {
                PanelKind::Timeline(0, room) => Some(room.0),
                _ => None,
            })
            .collect()
    });
    open.sort_unstable();
    open.dedup();
    assert!(open.contains(&1) && !open.contains(&11), "{open:?}");
    assert!(!workspace.read_with(cx, |ws, _| ws.entries_ticked()));
}

/// Ticked rooms can be left while a filter hides every row, and a menu that
/// was opened about ticked rooms does nothing once these have gone.
#[gpui::test]
fn an_act_on_ticks_is_never_on_the_selected_row(cx: &mut TestAppContext) {
    let (workspace, cx, leaves) = open(cx);
    press(cx, "g g x");
    workspace.update(cx, |ws, cx| ws.browse_tab(Tab::Direct, cx));
    fill(&workspace, cx);
    assert_eq!(rows(cx).len(), 0);
    assert!(workspace.read_with(cx, |ws, _| ws.membership_offers().leave));
    cx.dispatch_action(crate::workspace::membership_actions::Leave);
    cx.run_until_parked();
    assert_eq!(question(&workspace, cx).expect("it asks").rooms.len(), 1);
    // A second leave does not open another question beside it.
    let asked = heard(&leaves).len();
    cx.dispatch_action(crate::workspace::membership_actions::Leave);
    cx.run_until_parked();
    assert_eq!(heard(&leaves).len(), asked);
    press(cx, "escape");

    workspace.update(cx, |ws, cx| ws.browse_tab(Tab::Space(RoomKey(10)), cx));
    fill(&workspace, cx);
    press(cx, "j");
    cx.dispatch_action(crate::workspace::context_menu_actions::Open::default());
    cx.run_until_parked();
    assert!(menu(&workspace, cx).contains(&"unmark"));
    workspace.update(cx, |ws, cx| {
        let model = ws.accounts.get_mut(0).expect("the first");
        model.rooms.retain(|e| e.room.0 != 1);
        cx.notify();
    });
    cx.run_until_parked();
    pick(cx, "leave");
    assert!(
        question(&workspace, cx).is_none(),
        "not about the selected row"
    );
    assert_eq!(heard(&leaves).len(), asked);
}

/// The question takes the ticks it was opened with, and no others: those
/// made at another account meanwhile stay.
#[gpui::test]
fn agreeing_clears_only_its_own_ticks(cx: &mut TestAppContext) {
    let (first, leaves, _) = leaving();
    let (second, others, _) = leaving();
    let (workspace, cx) = workspace_of(cx, vec![first, second]);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_view(ViewKind::Navigator, window, cx);
        ws.browse_tab(Tab::Space(RoomKey(10)), cx);
    });
    fill(&workspace, cx);
    press(cx, "g g x");
    cx.dispatch_action(crate::workspace::membership_actions::Leave);
    cx.run_until_parked();
    workspace.update(cx, |ws, cx| {
        // The second has rooms with the same keys as the first.
        let (first, rest) = ws.accounts.split_first_mut().expect("two");
        let second = rest.first_mut().expect("two");
        second.rooms = first.rooms.clone();
        second.tab_rooms = first.tab_rooms.clone();
        second.tab_rooms_for = first.tab_rooms_for;
        ws.nav.account = 1;
        ws.settle_nav_ticks();
        cx.notify();
    });
    cx.run_until_parked();
    assert!(!workspace.read_with(cx, |ws, _| ws.entries_ticked()));
    cx.dispatch_action(nav::MarkAll);
    cx.run_until_parked();
    let there = workspace.read_with(cx, |ws, _| ws.entries_ticked());
    cx.dispatch_action(rooms::Confirm);
    cx.run_until_parked();
    assert_eq!(heard(&leaves).last(), Some(&(1, true)));
    assert_eq!(heard(&others), []);
    assert_eq!(workspace.read_with(cx, |ws, _| ws.entries_ticked()), there);
    assert!(there, "the other account's rows were ticked");
}
