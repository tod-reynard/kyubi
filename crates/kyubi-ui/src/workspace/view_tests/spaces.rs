// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the space browser (`space_browser.rs`, `space_edit.rs`,
//! `room_picker.rs`) with fake accounts, through the view host's requests
//! as the spaces module sends them: a subspace shown in place, paged
//! through the panel's account, its row drawn one level deeper under the
//! expanded subspace and gone again on a collapse; and the offer of
//! `spaces::AddChild` and `spaces::RemoveChild`, which names the account
//! the core lets edit the space rather than the panel's, with the room
//! picker over that account's joined rooms, closed and opened again, and
//! the edit sent through that account with the core's permit for it.

use std::sync::{Arc, Mutex};

use eyeball_im::VectorDiff;
use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::action_answer::TextKind;
use kyubi_core::layout::{
    AcctRef, Axis, ContextKey, OpenKind, PanelAccounts, PanelFacts, PanelRole, Side,
};
use kyubi_feature_api::host::{HostError, HostRequest};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::avatars::{Face, Profile};
use kyubi_matrix::account::knocking::KnockCommand;
use kyubi_matrix::account::membership::{MembershipChange, MembershipError};
use kyubi_matrix::account::rows::{Keys, RoomKey};
use kyubi_matrix::account::space_edits::{EditorLocal, SpaceEdit, SpaceEditError};
use kyubi_matrix::account::spaces::{
    HierarchyError, HierarchyUpdate, JoinRule, JoinedRoom, LeaveRoom, Membership, Paging,
    SpaceChild, SpaceRef, SpaceTarget,
};
use kyubi_matrix::storage::AcctId;

use super::super::Workspace;
use super::super::space_browser::{BrowserUi, LeaveUi, actions};
use super::workspace_of;
use crate::actions::palette;
use crate::snapshot::{ModelSnap, SpaceEditSnap};

/// The browser's context key in these tests.
pub(super) const BROWSER: u64 = 900;

/// What a fake actor heard: hierarchy commands, written out, and the space
/// edits it was sent, with the account each permit names.
#[derive(Default)]
struct Heard {
    said: Vec<String>,
    /// Whether questions about a room that may be added wait in `asked`.
    hold: bool,
    asked: Vec<Box<dyn FnOnce(EditorLocal) + Send>>,
    /// How the next edits are answered, last first; taken otherwise.
    answers: Vec<SpaceEditError>,
    edits: Vec<(Sent, SpaceRef, u32)>,
    /// The rooms the next question before a leave lists.
    leaves: Vec<LeaveRoom>,
    /// The rooms that were left, in order, each with why.
    left: Vec<(RoomKey, String)>,
    /// The room that can't be left.
    stays: Option<RoomKey>,
    /// Joins the homeserver has not answered: each is to be refused.
    joins: Vec<Box<dyn FnOnce() + Send>>,
}

/// What a space edit's permit allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sent {
    /// The room is added, and the space made its home space or not.
    Add {
        home: bool,
    },
    Remove,
}

/// An actor that reports `editor` for any space, `in_child` for any room
/// that may be added to one and `rooms` as its joined rooms, records the hierarchy commands and space edits it is sent, and
/// takes every edit.
struct Editing {
    acct: AcctId,
    editor: EditorLocal,
    in_child: EditorLocal,
    rooms: Vec<JoinedRoom>,
    heard: Arc<Mutex<Heard>>,
}

impl AccountHandle for Editing {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let Ok(mut heard) = self.heard.lock() else {
            return Ok(());
        };
        match command {
            Command::SpaceEditor { done, .. } => {
                let _answered = done.send(self.editor);
            }
            Command::SpaceParentEditor { done, .. } => {
                if heard.hold {
                    heard.asked.push(Box::new(move |report| {
                        let _answered = done.send(report);
                    }));
                } else {
                    let _answered = done.send(self.in_child);
                }
            }
            Command::JoinedRooms { done } => {
                let _answered = done.send(self.rooms.clone());
            }
            Command::OpenHierarchy {
                browser, target, ..
            } => {
                let target = match target {
                    SpaceTarget::Room(key) => format!("room {}", key.0),
                    SpaceTarget::Ref(_) => "ref".to_owned(),
                };
                heard.said.push(format!("open {browser} {target}"));
            }
            Command::PageHierarchy { browser, permit } => {
                heard
                    .said
                    .push(format!("page {browser} as {}", permit.account().raw()));
            }
            Command::PrepareLeave { done, .. } => {
                let _answered = done.send(Ok(std::mem::take(&mut heard.leaves)));
            }
            Command::ChangeMembership(change) => {
                let why = change.reason.map_or_default(|why| why.text().to_owned());
                heard.left.push((change.room, why));
                let answer = if heard.stays == Some(change.room) {
                    Err(MembershipError::Refused)
                } else {
                    Ok(MembershipChange::Left)
                };
                let _answered = change.done.send(answer);
            }
            Command::JoinChild { done, .. } => heard.joins.push(Box::new(move || {
                let _answered = done.send(Err(HierarchyError::Forbidden));
            })),
            Command::Knock(KnockCommand::Look { join_refused, .. }) => {
                heard.said.push(format!("look, refused: {join_refused}"));
            }
            Command::CloseHierarchy { browser } => heard.said.push(format!("close {browser}")),
            Command::EditSpaceChild {
                child, edit, done, ..
            } => {
                let (sent, account) = match edit {
                    SpaceEdit::Add(permit) | SpaceEdit::AddLike(permit, _) => {
                        let home = permit.parent();
                        (Sent::Add { home }, permit.account())
                    }
                    SpaceEdit::Remove(permit) => (Sent::Remove, permit.account()),
                };
                heard.edits.push((sent, child, account.raw()));
                let _answered = done.send(heard.answers.pop().map_or(Ok(()), Err));
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A fake account that reports `editor` and has joined `rooms`, whose home
/// space it may not set.
fn editing(
    editor: EditorLocal,
    rooms: Vec<JoinedRoom>,
) -> (Arc<dyn AccountHandle>, Arc<Mutex<Heard>>) {
    let in_child = EditorLocal {
        joined: true,
        power: 0,
        required: 50,
        ..EditorLocal::default()
    };
    editing_in(editor, in_child, rooms)
}

/// As [`editing`], reporting `in_child` of the rooms.
fn editing_in(
    editor: EditorLocal,
    in_child: EditorLocal,
    rooms: Vec<JoinedRoom>,
) -> (Arc<dyn AccountHandle>, Arc<Mutex<Heard>>) {
    let heard = Arc::new(Mutex::new(Heard::default()));
    let handle: Arc<dyn AccountHandle> = Arc::new(Editing {
        acct: AcctId::new_random(),
        editor,
        in_child,
        rooms,
        heard: Arc::clone(&heard),
    });
    (handle, heard)
}

/// A child row of `room`, named `name`.
pub(super) fn child(
    keys: &Keys,
    room: RoomKey,
    name: &str,
    is_space: bool,
    membership: Membership,
) -> SpaceChild {
    SpaceChild {
        room,
        handle: SpaceRef::of(keys, room).expect("an interned room"),
        face: Face::default(),
        name: name.to_owned(),
        topic: None,
        members: 2,
        join_rule: JoinRule::Public,
        is_space,
        membership,
        suggested: false,
    }
}

/// Opens browser `BROWSER` of the space `team` through account 1 in a
/// navigation panel, with `rows` as its first page, and returns the
/// panel's number.
pub(super) fn open_browser(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    team: (RoomKey, SpaceRef),
    rows: eyeball_im::Vector<SpaceChild>,
) -> u64 {
    let panel = workspace.update_in(cx, |ws, window, cx| {
        ws.browsers.insert(
            BROWSER,
            BrowserUi {
                account: 0,
                space: BROWSER + 1,
                room: Some(team.0),
                handle: Some(team.1),
                name: "team".to_owned(),
                rows,
                paging: Paging::Idle { end: true },
                waiting: 0,
                selection: 0,
                confirm: None,
                preview: None,
                leave: None,
                edit: None,
                expanded: Vec::new(),
            },
        );
        let facts = PanelFacts {
            context: ContextKey::new(BROWSER),
            role: PanelRole::Navigation,
            accounts: PanelAccounts::One(AcctRef::new(1)),
            per_room: true,
        };
        let from = ws.layout.focused_panel();
        ws.edit(window, cx, |l| l.open(from, facts, OpenKind::Target));
        ws.layout.focused_panel().raw()
    });
    cx.run_until_parked();
    panel
}

/// Sends `request` to the browser's panel with `selection` selected, and
/// returns its answer.
fn ask(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    panel: u64,
    request: HostRequest,
    selection: Option<usize>,
) -> Result<(), HostError> {
    let answer = workspace.update_in(cx, |ws, window, cx| {
        if let (Some(ui), Some(selection)) = (ws.browsers.get_mut(&BROWSER), selection) {
            ui.selection = selection;
        }
        ws.host_request(request, panel, window, cx)
    });
    cx.run_until_parked();
    answer
}

/// A room the leave question lists, the space itself when `target`.
fn leave_room(room: RoomKey, name: &str, target: bool) -> LeaveRoom {
    LeaveRoom {
        room,
        name: name.to_owned(),
        is_space: target,
        is_target: target,
        last_owner: false,
    }
}

/// Draws a frame of the window, as the app does before it shows one.
fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
}

/// The browser's rows as the snapshot gives them: name, depth, whether
/// expanded, whether selected.
fn rows(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Vec<(String, usize, bool, bool)> {
    cx.update(
        |_, cx| match workspace.read(cx).browser_model(BROWSER, cx) {
            Some(ModelSnap::SpaceBrowser { entries, .. }) => entries
                .iter()
                .map(|e| (e.name.clone(), e.depth, e.expanded, e.selected))
                .collect(),
            _ => Vec::new(),
        },
    )
}

/// The browser's waiting edit, as the snapshot gives it.
fn edit(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<SpaceEditSnap> {
    cx.update(
        |_, cx| match workspace.read(cx).browser_model(BROWSER, cx) {
            Some(ModelSnap::SpaceBrowser { edit, .. }) => edit,
            _ => None,
        },
    )
}

/// The edit's kind, the offered account, the accounts offered and whether
/// the picker is open for it.
fn offer(snap: Option<SpaceEditSnap>) -> Option<(&'static str, Option<usize>, Vec<usize>, bool)> {
    snap.filter(|e| !e.loading)
        .map(|e| (e.kind, e.account, e.offered, e.picking))
}

/// What the actor heard, written out.
fn said(heard: &Arc<Mutex<Heard>>) -> Vec<String> {
    heard.lock().map_or_else(|_| Vec::new(), |h| h.said.clone())
}

/// D1440: rooms that come above the selected one leave it selected, in the
/// browser's own list and in one shown in place; the snapshot says how many
/// more are waited for; and a question and a summary stay while their room
/// has a row, and go with it.
#[gpui::test]
fn the_selection_stays_on_its_room_while_others_come(cx: &mut TestAppContext) {
    let keys = Keys::default();
    let room_of = |id: &str| keys.room(id.try_into().expect("a room ID"));
    let team = room_of("!team:example.org");
    let named = |name: &str, membership| {
        let room = room_of(&format!("!{name}:example.org"));
        child(&keys, room, name, name == "projects", membership)
    };
    let (handle, _heard) = editing(EditorLocal::default(), Vec::new());
    let (workspace, cx) = workspace_of(cx, vec![handle]);
    let held = [named("planning", Membership::Joined)]
        .into_iter()
        .collect();
    let team_ref = SpaceRef::of(&keys, team).expect("an interned room");
    open_browser(&workspace, cx, (team, team_ref), held);
    let planning = room_of("!planning:example.org");
    workspace.update(cx, |ws, _| {
        ws.browsers.get_mut(&BROWSER).expect("open").confirm = Some(planning);
    });
    let tell = |cx: &mut VisualTestContext, rooms: &[&str], waiting| {
        let rooms = rooms.iter().map(|room| named(room, Membership::None));
        let values = rooms.collect();
        workspace.update(cx, |ws, _| {
            let waiting = HierarchyUpdate::Waiting(waiting);
            ws.apply_hierarchy(0, BROWSER, waiting);
            let rooms = HierarchyUpdate::Rooms(vec![VectorDiff::Reset { values }]);
            ws.apply_hierarchy(0, BROWSER, rooms);
        });
        draw(cx);
        cx.update(
            |_, cx| match workspace.read(cx).browser_model(BROWSER, cx) {
                Some(ModelSnap::SpaceBrowser {
                    entries,
                    waiting,
                    confirm,
                    ..
                }) => {
                    let selected = entries.iter().find(|entry| entry.selected);
                    let selected = selected.map(|entry| entry.name.clone());
                    (selected.unwrap_or_default(), waiting, confirm)
                }
                _ => panic!("the browser is open"),
            },
        )
    };
    let asked = Some(planning.0);
    assert_eq!(
        tell(cx, &["lobby", "projects", "planning", "roadmap"], 2),
        ("planning".to_owned(), 2, asked),
    );
    assert_eq!(
        tell(cx, &["lobby", "planning", "roadmap"], 1),
        ("planning".to_owned(), 1, asked),
        "a row above it went"
    );
    assert_eq!(
        tell(cx, &["lobby", "roadmap"], 0),
        ("roadmap".to_owned(), 0, None),
        "its own went, and the question with it"
    );
}

/// A subspace row expands in place: `spaces::Expand` on it opens a list of
/// its own on the panel's account and asks that account for a page under
/// the core's permit for a descendant. Its page's room is drawn under it,
/// one level deeper, with the subspace marked expanded and the row after
/// it at the top level again. `spaces::Collapse` on the room shown in
/// place collapses its subspace, selects that subspace's row and closes
/// the list on the actor; expanding a room that is not a space is refused.
#[gpui::test]
fn a_subspace_shown_in_place_draws_its_rows_one_level_deeper(cx: &mut TestAppContext) {
    let keys = Keys::default();
    let room_of = |id: &str| keys.room(id.try_into().expect("a room ID"));
    let team = room_of("!team:example.org");
    let projects = room_of("!projects:example.org");
    let planning = room_of("!planning:example.org");
    let roadmap = room_of("!roadmap:example.org");
    let (handle, heard) = editing(EditorLocal::default(), Vec::new());
    let (workspace, cx) = workspace_of(cx, vec![handle]);
    let mut page = eyeball_im::Vector::new();
    page.push_back(child(&keys, projects, "projects", true, Membership::None));
    page.push_back(child(
        &keys,
        planning,
        "planning",
        false,
        Membership::Joined,
    ));
    let team_ref = SpaceRef::of(&keys, team).expect("an interned room");
    let panel = open_browser(&workspace, cx, (team, team_ref), page);

    assert_eq!(
        ask(
            &workspace,
            cx,
            panel,
            HostRequest::ExpandSpaceChild,
            Some(1)
        ),
        Err(HostError::NotHere),
        "a room does not expand"
    );
    assert_eq!(
        ask(
            &workspace,
            cx,
            panel,
            HostRequest::ExpandSpaceChild,
            Some(0)
        ),
        Ok(())
    );
    let heard_now = said(&heard);
    let opened = heard_now
        .iter()
        .find_map(|s| {
            s.strip_prefix("open ")?
                .strip_suffix(&format!(" room {}", projects.0))
        })
        .and_then(|n| n.parse::<u64>().ok())
        .expect("the subspace opened on the panel's account");
    assert!(
        heard_now.contains(&format!("page {opened} as 1")),
        "its page asked of the panel's account: {heard_now:?}"
    );

    // The actor's page arrives.
    workspace.update(cx, |ws, _| {
        ws.apply_hierarchy(
            0,
            opened,
            HierarchyUpdate::Rooms(vec![VectorDiff::PushBack {
                value: child(&keys, roadmap, "roadmap", false, Membership::None),
            }]),
        );
        ws.apply_hierarchy(
            0,
            opened,
            HierarchyUpdate::Paging(Paging::Idle { end: true }),
        );
    });
    draw(cx);
    assert_eq!(
        rows(&workspace, cx),
        [
            ("projects".to_owned(), 0, true, true),
            ("roadmap".to_owned(), 1, false, false),
            ("planning".to_owned(), 0, false, false),
        ],
        "the subspace's room drawn under it, one level deeper"
    );

    // The absolute select the rows' accessibility Click handlers dispatch:
    // a row shown in place is named by its key and its expansion's
    // number, a top-level row by its key alone.
    let (roadmap_key, planning_key) = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        (
            ws.interned_context(0, roadmap).expect("drawn, so interned"),
            ws.interned_context(0, planning)
                .expect("drawn, so interned"),
        )
    });
    cx.dispatch_action(actions::Select {
        entry: roadmap_key,
        list: Some(opened),
    });
    cx.run_until_parked();
    let selected =
        |cx: &mut VisualTestContext| rows(&workspace, cx).into_iter().find(|r| r.3).map(|r| r.0);
    assert_eq!(selected(cx).as_deref(), Some("roadmap"));
    cx.dispatch_action(actions::Select {
        entry: roadmap_key,
        list: None,
    });
    cx.run_until_parked();
    assert_eq!(
        selected(cx).as_deref(),
        Some("roadmap"),
        "roadmap is no top-level row"
    );
    cx.dispatch_action(actions::Select {
        entry: planning_key,
        list: None,
    });
    cx.run_until_parked();
    assert_eq!(selected(cx).as_deref(), Some("planning"));

    // While the leave question waits, its rooms are selected by key and
    // not chosen, and the browser's rows are not selected.
    workspace.update(cx, |ws, _| {
        if let Some(ui) = ws.browsers.get_mut(&BROWSER) {
            ui.leave = Some(LeaveUi::listing(vec![
                leave_room(team, "team", true),
                leave_room(planning, "planning", false),
            ]));
        }
    });
    draw(cx);
    let leave = |cx: &mut VisualTestContext| {
        cx.update(
            |_, cx| match workspace.read(cx).browser_model(BROWSER, cx) {
                Some(ModelSnap::SpaceBrowser {
                    leave: Some(leave), ..
                }) => leave
                    .rooms
                    .iter()
                    .map(|r| (r.name.clone(), r.selected, r.chosen))
                    .collect(),
                _ => Vec::new(),
            },
        )
    };
    cx.dispatch_action(actions::SelectLeaveRoom { room: planning_key });
    cx.run_until_parked();
    assert_eq!(
        leave(cx),
        [
            ("team".to_owned(), false, true),
            ("planning".to_owned(), true, false),
        ],
        "selected, not chosen"
    );
    cx.dispatch_action(actions::Select {
        entry: roadmap_key,
        list: Some(opened),
    });
    cx.run_until_parked();
    assert_eq!(
        selected(cx).as_deref(),
        Some("planning"),
        "no row is selected while the question waits"
    );
    workspace.update(cx, |ws, _| {
        if let Some(ui) = ws.browsers.get_mut(&BROWSER) {
            ui.leave = None;
        }
    });

    // Collapsing from the room shown in place.
    assert_eq!(
        ask(
            &workspace,
            cx,
            panel,
            HostRequest::CollapseSpaceChild,
            Some(1)
        ),
        Ok(())
    );
    draw(cx);
    assert_eq!(
        rows(&workspace, cx),
        [
            ("projects".to_owned(), 0, false, true),
            ("planning".to_owned(), 0, false, false),
        ],
        "collapsed, with the subspace selected"
    );
    assert!(
        said(&heard).contains(&format!("close {opened}")),
        "the subspace's list closed on the actor"
    );
}

/// The question before a space is left takes a reason, which goes with the
/// space and each of its chosen rooms. They are left one after another, the
/// space last, as a task that ends by saying how many. The keys come back
/// from the field, and with them the answers.
#[gpui::test]
fn a_space_is_left_with_a_reason(cx: &mut TestAppContext) {
    let keys = Keys::default();
    let team = keys.room("!team:example.org".try_into().expect("a room ID"));
    let lobby = keys.room("!lobby:example.org".try_into().expect("a room ID"));
    let (handle, heard) = editing(EditorLocal::default(), Vec::new());
    let (workspace, cx) = workspace_of(cx, vec![handle]);
    let team_ref = SpaceRef::of(&keys, team).expect("an interned room");
    let rows = eyeball_im::Vector::new();
    let panel = open_browser(&workspace, cx, (team, team_ref), rows);
    let request = |cx: &mut VisualTestContext, request| {
        ask(&workspace, cx, panel, request, None).expect("the browser takes it");
    };
    let reason_chars = |cx: &mut VisualTestContext| {
        cx.update(
            |_, cx| match workspace.read(cx).browser_model(BROWSER, cx) {
                Some(ModelSnap::SpaceBrowser { leave, .. }) => leave.map(|l| l.reason_chars),
                _ => None,
            },
        )
    };
    let listed = || {
        vec![
            leave_room(lobby, "lobby", false),
            leave_room(team, "team", true),
        ]
    };
    heard.lock().expect("one test").leaves = listed();
    request(cx, HostRequest::LeaveSpace);
    cx.simulate_keystrokes("r");
    cx.simulate_input("we moved");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(reason_chars(cx), Some(8), "enter sends nothing");
    let has_the_keys = |cx: &mut VisualTestContext| {
        workspace.update_in(cx, |ws, window, _| {
            ws.focus_handles[&panel].is_focused(window)
        })
    };
    assert!(has_the_keys(cx), "the question, not the field");
    request(cx, HostRequest::ToggleLeaveRoom);
    // Also when a button is pressed while the field has the keys.
    cx.simulate_keystrokes("tab");
    assert!(!has_the_keys(cx));
    request(cx, HostRequest::ConfirmLeaveSpace);
    assert!(has_the_keys(cx));
    assert_eq!(reason_chars(cx), None);
    let left = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        let left = std::mem::take(&mut heard.lock().expect("one test").left);
        let said = workspace.read_with(cx, |ws, _| ws.notice.clone());
        (left, said.map(|said| said.to_string()))
    };
    let why = || "we moved".to_owned();
    let said = Some("Left the space and 1 of its rooms".to_owned());
    assert_eq!(left(cx), (vec![(lobby, why()), (team, why())], said));

    // The next question starts empty.
    heard.lock().expect("one test").leaves = listed();
    request(cx, HostRequest::LeaveSpace);
    assert_eq!(reason_chars(cx), Some(0));
    request(cx, HostRequest::ConfirmLeaveSpace);
    let said = Some("Left the space".to_owned());
    assert_eq!(left(cx), (vec![(team, String::new())], said));

    // A room that can't be left does not keep the user in the space.
    {
        let mut heard = heard.lock().expect("one test");
        heard.leaves = listed();
        heard.stays = Some(lobby);
    }
    request(cx, HostRequest::LeaveSpace);
    request(cx, HostRequest::ToggleLeaveRoom);
    request(cx, HostRequest::ConfirmLeaveSpace);
    let (asked, _) = left(cx);
    assert_eq!(asked, [(lobby, String::new()), (team, String::new())]);
    let task = workspace.read_with(cx, |ws, _| {
        let tasks = ws.tasks_snap().tasks.into_iter();
        tasks.max_by_key(|task| task.id).expect("it is listed")
    });
    assert_eq!((task.kind, task.state), ("rooms", "missed"));
    assert!(task.offers.contains(&"try_again"), "{:?}", task.offers);
}

/// Each question of the browser stands beside the header's buttons, which
/// the spaces module does the work of: no two of them share an ID,
/// which would keep one from a screen reader and stop a development build
/// (B494).
#[gpui::test]
fn the_questions_stand_beside_the_headers_buttons(cx: &mut TestAppContext) {
    let keys = Keys::default();
    let team = keys.room("!team:example.org".try_into().expect("a room ID"));
    let lobby = keys.room("!lobby:example.org".try_into().expect("a room ID"));
    let (handle, _heard) = editing(EditorLocal::default(), Vec::new());
    let (workspace, cx) = workspace_of(cx, vec![handle]);
    let mut page = eyeball_im::Vector::new();
    page.push_back(child(&keys, lobby, "lobby", false, Membership::None));
    let team_ref = SpaceRef::of(&keys, team).expect("an interned room");
    let panel = open_browser(&workspace, cx, (team, team_ref), page);
    let button =
        Box::leak(format!("kyubi.panel.space_browser.{panel}.leave_space").into_boxed_str());
    let questions: [fn(&mut BrowserUi, RoomKey, RoomKey); 3] = [
        |ui, _, lobby| ui.confirm = Some(lobby),
        |ui, _, _| ui.leave = Some(LeaveUi::default()),
        |ui, team, lobby| {
            ui.leave = Some(LeaveUi::listing(vec![
                leave_room(team, "team", true),
                leave_room(lobby, "lobby", false),
            ]));
        },
    ];
    for open in questions {
        workspace.update(cx, |ws, cx| {
            let ui = ws.browsers.get_mut(&BROWSER).expect("the browser");
            ui.confirm = None;
            ui.leave = None;
            open(ui, team, lobby);
            cx.notify();
        });
        // The contract every view test holds judges the frame.
        draw(cx);
        assert!(cx.debug_bounds(button).is_some(), "the header's button");
    }
}

/// `spaces::AddChild` offers the account the core names, not the panel's:
/// the browser browses as account 1, which may not change the space's
/// rooms, and only account 2 is offered. Confirming opens the room picker
/// over account 2's joined rooms; closing it keeps the edit waiting, and
/// the picker opens again. The room chosen by keyboard is added through
/// account 2 with the core's permit for account 2, and the picker and the
/// edit close. `spaces::RemoveChild` on a row offers account 2 alone again
/// and removes that row's room through it; a cancelled edit sends nothing,
/// and account 1 is sent no edit at all.
#[gpui::test]
fn the_offer_names_the_editor_and_the_picker_adds_through_it(cx: &mut TestAppContext) {
    let keys = Keys::default();
    let room_of = |id: &str| keys.room(id.try_into().expect("a room ID"));
    let team = room_of("!team:example.org");
    let planning = room_of("!planning:example.org");
    let general = room_of("!general:example.org");
    let office = room_of("!office:example.org");
    let handle_of = |room| SpaceRef::of(&keys, room).expect("an interned room");
    let joined = |room, name: &str| JoinedRoom {
        handle: handle_of(room),
        room,
        name: name.to_owned(),
        is_space: false,
    };
    let member = EditorLocal {
        joined: true,
        power: 0,
        required: 50,
        creators_unlimited: false,
        is_creator: false,
    };
    let editor = EditorLocal {
        power: 50,
        ..member
    };
    let (first, first_heard) = editing(member, vec![joined(general, "general")]);
    let (second, second_heard) = editing(
        editor,
        // The space is one of its rooms, and is not offered to itself (bug
        // B326).
        vec![
            joined(team, "team"),
            joined(general, "general"),
            joined(office, "office"),
        ],
    );
    let (workspace, cx) = workspace_of(cx, vec![first, second]);
    let mut page = eyeball_im::Vector::new();
    page.push_back(child(
        &keys,
        planning,
        "planning",
        false,
        Membership::Joined,
    ));
    let panel = open_browser(&workspace, cx, (team, handle_of(team)), page);
    let picker_open = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).room_picker.is_some())
    };

    // A cancelled add sends nothing.
    assert_eq!(
        ask(&workspace, cx, panel, HostRequest::AddSpaceChild, None),
        Ok(())
    );
    assert_eq!(
        offer(edit(&workspace, cx)),
        Some(("add", Some(2), vec![2], false)),
        "only account 2 is offered"
    );
    assert_eq!(
        ask(&workspace, cx, panel, HostRequest::CancelSpaceEdit, None),
        Ok(())
    );
    assert!(edit(&workspace, cx).is_none(), "cancelled");

    // The add, through the picker.
    assert_eq!(
        ask(&workspace, cx, panel, HostRequest::AddSpaceChild, None),
        Ok(())
    );
    assert_eq!(
        ask(&workspace, cx, panel, HostRequest::NextSpaceEditor, None),
        Ok(())
    );
    assert_eq!(
        offer(edit(&workspace, cx)),
        Some(("add", Some(2), vec![2], false)),
        "the one account offered stays offered"
    );
    assert_eq!(
        ask(&workspace, cx, panel, HostRequest::ConfirmSpaceEdit, None),
        Ok(())
    );
    draw(cx);
    assert!(picker_open(&workspace, cx), "the room picker opened");
    assert_eq!(
        offer(edit(&workspace, cx)),
        Some(("add", Some(2), vec![2], true))
    );
    cx.dispatch_action(palette::Close);
    cx.run_until_parked();
    assert!(!picker_open(&workspace, cx), "the picker closed");
    assert_eq!(
        offer(edit(&workspace, cx)),
        Some(("add", Some(2), vec![2], false)),
        "the add waits again"
    );
    assert_eq!(
        ask(&workspace, cx, panel, HostRequest::ConfirmSpaceEdit, None),
        Ok(())
    );
    draw(cx);
    assert!(picker_open(&workspace, cx), "the room picker opened again");
    // Account 2's rooms in their own order without the space, the query
    // being empty: the second is `office`.
    cx.dispatch_action(palette::SelectNext);
    cx.dispatch_action(palette::Confirm);
    cx.run_until_parked();
    assert!(
        !picker_open(&workspace, cx),
        "the picker closed on the choice"
    );
    assert!(edit(&workspace, cx).is_none(), "the edit was sent");

    // The remove of the selected row.
    assert_eq!(
        ask(
            &workspace,
            cx,
            panel,
            HostRequest::RemoveSpaceChild,
            Some(0)
        ),
        Ok(())
    );
    assert_eq!(
        offer(edit(&workspace, cx)),
        Some(("remove", Some(2), vec![2], false))
    );
    assert_eq!(
        ask(&workspace, cx, panel, HostRequest::ConfirmSpaceEdit, None),
        Ok(())
    );
    assert!(edit(&workspace, cx).is_none(), "the remove was sent");

    let edits = |heard: &Arc<Mutex<Heard>>| {
        heard
            .lock()
            .map_or_else(|_| Vec::new(), |h| h.edits.clone())
    };
    assert_eq!(
        edits(&second_heard),
        [
            (Sent::Add { home: false }, handle_of(office), 2),
            (Sent::Remove, handle_of(planning), 2),
        ],
        "both edits through account 2, under its own permit"
    );
    assert!(edits(&first_heard).is_empty(), "account 1 is sent no edit");
}

/// Where the account may also set the chosen room's home space, the browser
/// asks about it before the room is added, with the box unticked (D81,
/// RL-21). `spaces::ToggleHomeSpace` ticks and unticks it; the permit names the parent only while it is ticked
/// (RL-22). Cancelling sends nothing.
#[gpui::test]
fn a_rooms_home_space_is_a_box_to_tick(cx: &mut TestAppContext) {
    let keys = Keys::default();
    let room_of = |id: &str| keys.room(id.try_into().expect("a room ID"));
    let team = room_of("!team:example.org");
    let office = room_of("!office:example.org");
    let handle_of = |room| SpaceRef::of(&keys, room).expect("an interned room");
    let able = EditorLocal {
        joined: true,
        power: 50,
        required: 50,
        ..EditorLocal::default()
    };
    let (account, heard) = editing_in(
        able,
        able,
        vec![JoinedRoom {
            handle: handle_of(office),
            room: office,
            name: "office".to_owned(),
            is_space: false,
        }],
    );
    let (workspace, cx) = workspace_of(cx, vec![account]);
    let panel = open_browser(
        &workspace,
        cx,
        (team, handle_of(team)),
        eyeball_im::Vector::new(),
    );
    let pick = |cx: &mut VisualTestContext| {
        for request in [HostRequest::AddSpaceChild, HostRequest::ConfirmSpaceEdit] {
            assert_eq!(ask(&workspace, cx, panel, request, None), Ok(()));
        }
        draw(cx);
        cx.dispatch_action(palette::Confirm);
        cx.run_until_parked();
        draw(cx);
    };
    let home = |cx: &mut VisualTestContext| edit(&workspace, cx).and_then(|e| e.home);
    let sent = || {
        heard
            .lock()
            .map_or_else(|_| Vec::new(), |h| h.edits.clone())
    };

    pick(cx);
    assert_eq!(home(cx), Some(false), "asked about, and not ticked");
    assert_eq!(sent(), [], "nothing sent before the answer");
    let toggle = HostRequest::ToggleHomeSpace;
    assert_eq!(ask(&workspace, cx, panel, toggle, None), Ok(()));
    assert_eq!(home(cx), Some(true));
    assert_eq!(ask(&workspace, cx, panel, toggle, None), Ok(()));
    assert_eq!(home(cx), Some(false));
    let confirm = HostRequest::ConfirmSpaceEdit;
    assert_eq!(ask(&workspace, cx, panel, confirm, None), Ok(()));
    assert!(edit(&workspace, cx).is_none(), "the add was sent");

    pick(cx);
    assert_eq!(ask(&workspace, cx, panel, toggle, None), Ok(()));
    assert_eq!(ask(&workspace, cx, panel, confirm, None), Ok(()));

    pick(cx);
    let cancel = HostRequest::CancelSpaceEdit;
    assert_eq!(ask(&workspace, cx, panel, cancel, None), Ok(()));
    assert_eq!(
        sent(),
        [
            (Sent::Add { home: false }, handle_of(office), 1),
            (Sent::Add { home: true }, handle_of(office), 1),
        ]
    );
    // The box is shown only while a room is being added.
    assert_eq!(
        ask(&workspace, cx, panel, toggle, None),
        Err(HostError::NotHere)
    );
}

/// A removed account has joined nothing any more: the rows stop naming it,
/// also when its answer is still on the way (bug B323).
#[gpui::test]
fn a_removed_account_is_named_joined_on_no_row(cx: &mut TestAppContext) {
    let keys = Keys::default();
    let room_of = |id: &str| keys.room(id.try_into().expect("a room ID"));
    let team = room_of("!team:example.org");
    let general = room_of("!general:example.org");
    let handle_of = |room| SpaceRef::of(&keys, room).expect("an interned room");
    let joined = || {
        vec![JoinedRoom {
            handle: handle_of(general),
            room: general,
            name: "general".to_owned(),
            is_space: false,
        }]
    };
    let (first, _) = editing(EditorLocal::default(), joined());
    let (second, _) = editing(EditorLocal::default(), joined());
    let (workspace, cx) = workspace_of(cx, vec![first, second]);
    let mut page = eyeball_im::Vector::new();
    page.push_back(child(&keys, general, "general", false, Membership::Joined));
    let _panel = open_browser(&workspace, cx, (team, handle_of(team)), page);
    let marks = |ws: &Workspace, cx: &gpui::App| match ws.browser_model(BROWSER, cx) {
        Some(ModelSnap::SpaceBrowser { entries, .. }) => {
            entries.first().map_or(0, |e| e.joined_by.len())
        }
        _ => 0,
    };
    workspace.update(cx, Workspace::refresh_joined);
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| marks(workspace.read(cx), cx)), 2);
    workspace.update(cx, |ws, cx| {
        // Asked, and removed before the answer is taken.
        ws.refresh_joined(cx);
        ws.accounts[1].removed = true;
        ws.account_removed(1, cx);
        assert_eq!(marks(ws, cx), 1, "the removed account is gone at once");
    });
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| marks(workspace.read(cx), cx)), 1);
}

/// Two accounts that may add `office` to `team` and set its home space, and
/// the browser of `team` with an add picked as account 1, whose actor
/// `first` says holds its answers or not.
fn two_adders(
    cx: &mut TestAppContext,
    hold: bool,
) -> (
    Entity<Workspace>,
    &mut VisualTestContext,
    u64,
    [Arc<Mutex<Heard>>; 2],
) {
    let keys = Keys::default();
    let room_of = |id: &str| keys.room(id.try_into().expect("a room ID"));
    let team = room_of("!team:example.org");
    let office = room_of("!office:example.org");
    let handle_of = |room| SpaceRef::of(&keys, room).expect("an interned room");
    let able = EditorLocal {
        joined: true,
        power: 50,
        required: 50,
        ..EditorLocal::default()
    };
    let rooms = || {
        vec![JoinedRoom {
            handle: handle_of(office),
            room: office,
            name: "office".to_owned(),
            is_space: false,
        }]
    };
    let (first, first_heard) = editing_in(able, able, rooms());
    let (second, second_heard) = editing_in(able, able, rooms());
    if let Ok(mut heard) = first_heard.lock() {
        heard.hold = hold;
    }
    let (workspace, cx) = workspace_of(cx, vec![first, second]);
    let panel = open_browser(
        &workspace,
        cx,
        (team, handle_of(team)),
        eyeball_im::Vector::new(),
    );
    for request in [HostRequest::AddSpaceChild, HostRequest::ConfirmSpaceEdit] {
        assert_eq!(ask(&workspace, cx, panel, request, None), Ok(()));
    }
    draw(cx);
    cx.dispatch_action(palette::Confirm);
    cx.run_until_parked();
    draw(cx);
    (workspace, cx, panel, [first_heard, second_heard])
}

/// The answer about a room counts for the pick that asked for it alone:
/// while it is awaited nothing is sent and no room is chosen, and one that
/// comes after the user went to another account, and back, adds nothing.
#[gpui::test]
fn a_late_answer_about_a_room_the_user_dropped_adds_nothing(cx: &mut TestAppContext) {
    let (workspace, cx, panel, heard) = two_adders(cx, true);
    let sent = || {
        heard
            .iter()
            .map(|h| h.lock().map_or(0, |h| h.edits.len()))
            .sum::<usize>()
    };
    let confirm = HostRequest::ConfirmSpaceEdit;
    assert_eq!(
        ask(&workspace, cx, panel, confirm, None),
        Err(HostError::NotHere),
        "the account is still being asked"
    );
    for _ in 0..2 {
        let next = HostRequest::NextSpaceEditor;
        assert_eq!(ask(&workspace, cx, panel, next, None), Ok(()));
    }
    // The level would not offer the box, so an answer that counted would
    // send the add at once.
    let asked = heard[0]
        .lock()
        .map_or_else(|_| Vec::new(), |mut h| std::mem::take(&mut h.asked));
    assert_eq!(asked.len(), 1);
    for answer in asked {
        answer(EditorLocal::default());
    }
    cx.run_until_parked();
    assert_eq!(sent(), 0);
    let waits = edit(&workspace, cx).expect("the add still waits for a room");
    assert_eq!((waits.account, waits.home), (Some(1), None));
}

/// What the browser says of an add that was refused or done by half: a
/// room that was added without its home space is listed again and said to
/// be added, and a level that dropped since the dialog opened is named.
#[gpui::test]
fn an_add_done_by_half_says_so(cx: &mut TestAppContext) {
    let (workspace, cx, panel, heard) = two_adders(cx, false);
    let failed = matrix_sdk::Error::InsufficientData;
    for (error, said_of_it, kind, listed_again) in [
        (
            SpaceEditError::Parent(Box::new(failed)),
            "Added the room, but its home space could not be set",
            TextKind::Failed,
            true,
        ),
        (
            SpaceEditError::ParentNotAllowed,
            "Refused: that account may no longer set the room's home space",
            TextKind::Refused,
            false,
        ),
        (
            SpaceEditError::NotAllowed,
            "Refused: that account may no longer change this space's rooms",
            TextKind::Refused,
            false,
        ),
    ] {
        if edit(&workspace, cx).is_none() {
            for request in [HostRequest::AddSpaceChild, HostRequest::ConfirmSpaceEdit] {
                assert_eq!(ask(&workspace, cx, panel, request, None), Ok(()));
            }
            draw(cx);
            cx.dispatch_action(palette::Confirm);
            cx.run_until_parked();
        }
        let before = said(&heard[0]).len();
        if let Ok(mut heard) = heard[0].lock() {
            heard.answers.push(error);
        }
        for request in [HostRequest::ToggleHomeSpace, HostRequest::ConfirmSpaceEdit] {
            assert_eq!(ask(&workspace, cx, panel, request, None), Ok(()));
        }
        let status = cx.update(|_, cx| workspace.read(cx).status.clone());
        let status = status.expect("the browser says how it went");
        assert_eq!((&*status, status.kind()), (said_of_it, kind));
        assert_eq!(said(&heard[0]).len() > before, listed_again, "{said_of_it}");
    }
}

/// In a narrow panel the account a browser browses as gives way: it covers
/// neither the space's name nor the header's buttons.
#[gpui::test]
fn the_account_covers_nothing_in_a_narrow_header(cx: &mut TestAppContext) {
    let keys = Keys::default();
    let team = keys.room("!team:example.org".try_into().expect("a room ID"));
    let (first, _) = editing(EditorLocal::default(), Vec::new());
    let (second, _) = editing(EditorLocal::default(), Vec::new());
    let (workspace, cx) = workspace_of(cx, vec![first, second]);
    let team_ref = SpaceRef::of(&keys, team).expect("an interned room");
    let panel = open_browser(&workspace, cx, (team, team_ref), eyeball_im::Vector::new());
    workspace.update(cx, |ws, cx| {
        ws.accounts[0].own_profile = Some(Profile {
            display_name: None,
            user_id: "@a-user-with-a-long-name:matrix.example.org".to_owned(),
            face: Face::default(),
        });
        cx.notify();
    });
    for width in [250., 280., 340., 420., 900.] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(700.)));
        draw(cx);
        let mut at = |part: &str| {
            let selector: &'static str = Box::leak(part.to_owned().into_boxed_str());
            cx.debug_bounds(selector)
                .unwrap_or_else(|| panic!("{part} is drawn at {width}"))
        };
        let name = at(&format!("sbheader-{panel}-name"));
        let account = at(&format!("sbheader-{panel}-account"));
        let buttons = at(&format!("sbheader-{panel}-buttons"));
        assert!(name.size.width >= gpui::px(12.), "{width}: {name:?}");
        assert!(name.right() <= account.left(), "{width}: {account:?}");
        assert!(account.right() <= buttons.left(), "{width}: {account:?}");
    }
}

/// A join the homeserver forbids asks it whether the room takes requests,
/// where the user stayed in the browser; where they went to another panel
/// meanwhile nothing more is asked, and they are told.
#[gpui::test]
fn a_forbidden_join_asks_on_only_where_the_user_stayed(cx: &mut TestAppContext) {
    let (handle, heard) = editing(EditorLocal::default(), Vec::new());
    let (workspace, cx) = workspace_of(cx, vec![handle]);
    let keys = Keys::default();
    let key = |id: &str| keys.room(id.try_into().expect("a room ID"));
    let team = key("!team:example.org");
    let door = key("!door:example.org");
    let rows = [child(&keys, door, "door", false, Membership::None)];
    let space = (team, SpaceRef::of(&keys, team).expect("interned"));
    let panel = open_browser(&workspace, cx, space, rows.into_iter().collect());
    for goes in [false, true] {
        for request in [
            HostRequest::JoinSpaceChild,
            HostRequest::ConfirmJoinSpaceChild,
        ] {
            assert_eq!(ask(&workspace, cx, panel, request, Some(0)), Ok(()));
        }
        if goes {
            workspace.update_in(cx, |ws, window, cx| {
                let kind = OpenKind::Beside(Axis::Horizontal, Side::After);
                ws.open_room(0, team, kind, window, cx);
            });
            cx.run_until_parked();
        }
        heard.lock().expect("one test").said.clear();
        let refuse = heard.lock().expect("one test").joins.pop();
        refuse.expect("a join")();
        cx.run_until_parked();
        let status = workspace.update(cx, |ws, _| ws.status.as_deref().map(str::to_owned));
        if goes {
            assert_eq!(said(&heard), Vec::<String>::new());
            assert!(status.is_some_and(|s| s.contains("went on to something else")));
        } else {
            assert_eq!(said(&heard), ["look, refused: true"]);
        }
    }
}
