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
use kyubi_core::layout::{AcctRef, ContextKey, OpenKind, PanelAccounts, PanelFacts, PanelRole};
use kyubi_feature_api::host::{HostError, HostRequest};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::rows::{Keys, RoomKey};
use kyubi_matrix::account::space_edits::{EditorLocal, SpaceEdit};
use kyubi_matrix::account::spaces::{
    HierarchyUpdate, JoinRule, JoinedRoom, LeaveRoom, Membership, Paging, SpaceChild, SpaceRef,
    SpaceTarget,
};
use kyubi_matrix::storage::AcctId;

use super::super::Workspace;
use super::super::space_browser::{BrowserUi, LeaveUi, actions};
use super::workspace_of;
use crate::actions::palette;
use crate::snapshot::{ModelSnap, SpaceEditSnap};

/// The browser's context key in these tests.
const BROWSER: u64 = 900;

/// What a fake actor heard: hierarchy commands, written out, and the space
/// edits it was sent, with the account each permit names.
#[derive(Default)]
struct Heard {
    said: Vec<String>,
    edits: Vec<(SpaceEdit, SpaceRef, u32)>,
}

/// An actor that reports `editor` for any space and `rooms` as its joined
/// rooms, records the hierarchy commands and space edits it is sent, and
/// takes every edit.
struct Editing {
    acct: AcctId,
    editor: EditorLocal,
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
            Command::CloseHierarchy { browser } => heard.said.push(format!("close {browser}")),
            Command::EditSpaceChild {
                permit,
                child,
                edit,
                done,
                ..
            } => {
                heard.edits.push((edit, child, permit.account().raw()));
                let _answered = done.send(Ok(()));
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A fake account that reports `editor` and has joined `rooms`.
fn editing(
    editor: EditorLocal,
    rooms: Vec<JoinedRoom>,
) -> (Arc<dyn AccountHandle>, Arc<Mutex<Heard>>) {
    let heard = Arc::new(Mutex::new(Heard::default()));
    let handle: Arc<dyn AccountHandle> = Arc::new(Editing {
        acct: AcctId::new_random(),
        editor,
        rooms,
        heard: Arc::clone(&heard),
    });
    (handle, heard)
}

/// A child row of `room`, named `name`.
fn child(
    keys: &Keys,
    room: RoomKey,
    name: &str,
    is_space: bool,
    membership: Membership,
) -> SpaceChild {
    SpaceChild {
        room,
        handle: SpaceRef::of(keys, room).expect("an interned room"),
        name: name.to_owned(),
        topic: None,
        members: 2,
        join_rule: JoinRule::Public,
        is_space,
        membership,
        suggested: false,
        children: u64::from(is_space),
    }
}

/// Opens browser `BROWSER` of the space `team` through account 1 in a
/// navigation panel, with `rows` as its first page, and returns the
/// panel's number.
fn open_browser(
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
    cx.update(|_, cx| match workspace.read(cx).browser_model(BROWSER) {
        Some(ModelSnap::SpaceBrowser { entries, .. }) => entries
            .iter()
            .map(|e| (e.name.clone(), e.depth, e.expanded, e.selected))
            .collect(),
        _ => Vec::new(),
    })
}

/// The browser's waiting edit, as the snapshot gives it.
fn edit(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<SpaceEditSnap> {
    cx.update(|_, cx| match workspace.read(cx).browser_model(BROWSER) {
        Some(ModelSnap::SpaceBrowser { edit, .. }) => edit,
        _ => None,
    })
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
        cx.update(|_, cx| match workspace.read(cx).browser_model(BROWSER) {
            Some(ModelSnap::SpaceBrowser {
                leave: Some(leave), ..
            }) => leave
                .rooms
                .iter()
                .map(|r| (r.name.clone(), r.selected, r.chosen))
                .collect(),
            _ => Vec::new(),
        })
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
        vec![joined(general, "general"), joined(office, "office")],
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
    // Account 2's rooms in their own order, the query being empty: the
    // second is `office`.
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
            (SpaceEdit::Add, handle_of(office), 2),
            (SpaceEdit::Remove, handle_of(planning), 2),
        ],
        "both edits through account 2, under its own permit"
    );
    assert!(edits(&first_heard).is_empty(), "account 1 is sent no edit");
}
