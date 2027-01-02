// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of "History" in the Manage view (D1267).

use std::sync::{Arc, Mutex};

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::moderation_log::{Choice, Group};
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::changes::{Change, Deed, MEMBER, What};
use kyubi_matrix::account::moderation::Failure;
use kyubi_matrix::account::moderation_log::{Did, Done};
use kyubi_matrix::account::rows::{Person, RoomKey, UserKey};

use super::{
    Found, Heard, click, deliver, drawn, hear, manage, open, open_manage, press, room, said,
};
use crate::snapshot::{ManageHistorySnap, ModelSnap};
use crate::workspace::{PanelKind, Workspace};

/// 2027-01-01, 00:00 UTC.
const NEW_YEAR: u64 = 1_798_761_600_000;

const EVENT: &str = "https://matrix.to/#/!tea:example.org/$ban?via=example.org";

fn somebody(user: u64) -> Person {
    Person {
        user: UserKey(user),
        name: format!("Person {user}"),
        id: Some(format!("@user{user}:example.org")),
        face: Face::default(),
    }
}

fn banned(by: u64, whom: u64, time: u64) -> Done {
    let what = What::Member {
        who: somebody(whom),
        deed: Deed::Banned,
        reason: Some("Spam".into()),
    };
    Done {
        by: somebody(by),
        did: Did::Change(Box::new(Change {
            event_type: MEMBER.into(),
            known: true,
            what,
            guarded: false,
        })),
        time,
        href: Some(EVENT.into()),
    }
}

fn deleted(by: u64, of: Option<u64>, time: u64) -> Done {
    Done {
        by: somebody(by),
        did: Did::Deleted {
            of: of.map(somebody),
            reason: None,
        },
        time,
        href: None,
    }
}

/// A ban, three deleted messages of one person, and one of nobody known.
fn first() -> Found {
    let done = vec![
        banned(2, 3, NEW_YEAR + 5),
        deleted(2, Some(4), NEW_YEAR + 4),
        deleted(2, Some(4), NEW_YEAR + 3),
        deleted(2, Some(4), NEW_YEAR + 2),
        deleted(5, None, NEW_YEAR + 1),
    ];
    Ok((done, true))
}

/// The Manage view of room 1, where the steps of reading find `steps`.
fn manage_with(
    cx: &mut TestAppContext,
    steps: Vec<Found>,
) -> (Entity<Workspace>, Arc<Mutex<Heard>>, &mut VisualTestContext) {
    let (workspace, heard, cx) = open(cx);
    heard.lock().expect("no thread panicked with it").steps = steps;
    open_manage(&workspace, cx, 100);
    (workspace, heard, cx)
}

fn snap(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<ManageHistorySnap> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Manage { history, .. }) => history,
            _ => panic!("the Manage view has the focus"),
        }
    })
}

fn shown(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> ManageHistorySnap {
    snap(workspace, cx).expect("the history is shown")
}

fn tree(cx: &mut VisualTestContext) -> String {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.debug_a11y_tree_json().expect("the tree is there")
    })
}

/// By keys alone: Shift+H reads and shows it, nothing before that; `j` selects,
/// Enter goes to the event, `b` reads on, `l` shows another kind, `r` reads
/// afresh, and Escape goes back to the lines.
#[gpui::test]
fn the_history_is_read_by_keys(cx: &mut TestAppContext) {
    let older = Ok((vec![banned(3, 4, NEW_YEAR)], false));
    let (workspace, heard, cx) = manage_with(cx, vec![first(), older]);
    assert_eq!(snap(&workspace, cx), None);
    assert_eq!(hear(&heard, |h| h.read.len()), 0, "nothing is read before");
    press(cx, "shift-h");
    let page = shown(&workspace, cx);
    assert_eq!(page.kind, "everything");
    assert_eq!(page.entries, [MEMBER, "deleted 3", "deleted 1"]);
    assert!(page.more && !page.reading && !page.failed);
    let read = tree(cx);
    for words in [
        "Person 2 banned Person 3: \u{201c}Spam\u{201d}",
        "Person 2 deleted 3 messages of Person 4",
        "Person 5 deleted a message (author not known)",
        "Read back to ",
    ] {
        assert!(read.contains(words), "{words} in {read}");
    }
    assert!(!read.contains("example.org"), "no ID is read out: {read}");

    press(cx, "enter");
    let opened = || hear(&heard, |h| h.opened.clone());
    assert_eq!(opened(), [(EVENT.to_owned(), false)]);
    press(cx, "j");
    assert_eq!(shown(&workspace, cx).selected, 1);
    press(cx, "enter");
    assert!(said(&workspace, cx).contains("nothing leads to this event"));
    assert_eq!(opened().len(), 1);

    press(cx, "b");
    let page = shown(&workspace, cx);
    assert_eq!((page.entries.len(), page.more), (4, false));
    assert_eq!(page.selected, 1, "the selection stays");
    assert!(tree(cx).contains("This is all that your homeserver shows."));
    press(cx, "b");
    assert!(said(&workspace, cx).contains("nothing older"));

    press(cx, "l l");
    let page = shown(&workspace, cx);
    assert_eq!((page.kind, page.selected), ("messages", 0));
    assert!(tree(cx).contains("Nothing found."));
    press(cx, "r h");
    let only = |group| (Choice::Only(group), 0);
    let asked = [
        (Choice::Everything, 0),
        (Choice::Everything, 3),
        only(Group::People),
        only(Group::Messages),
        only(Group::Messages),
        only(Group::People),
    ];
    assert_eq!(hear(&heard, |h| h.read.clone()), asked);
    press(cx, "escape");
    assert_eq!(snap(&workspace, cx), None);
}

/// By the mouse alone: the button at the top, a kind, an entry's button, more,
/// a name, and the way back.
#[gpui::test]
fn the_history_is_read_by_mouse(cx: &mut TestAppContext) {
    let older = Ok((vec![banned(3, 4, NEW_YEAR)], false));
    let steps = vec![Ok((Vec::new(), false)), first(), older];
    let (workspace, heard, cx) = manage_with(cx, steps);
    let press_on = |cx: &mut VisualTestContext, end: &str| {
        let at = drawn(cx, "kyubi.panel.manage.", end);
        click(cx, at);
    };
    press_on(cx, ".show_history");
    press_on(cx, ".history.kind.1");
    assert_eq!(shown(&workspace, cx).kind, "people");
    press_on(cx, ".history.entry.1");
    assert_eq!(shown(&workspace, cx).selected, 1);
    press_on(cx, ".history.more");
    assert_eq!(shown(&workspace, cx).entries.len(), 4);
    press_on(cx, ".history.entry.0");
    press_on(cx, ".history.entry.0.go");
    press_on(cx, ".history.back");
    assert_eq!(snap(&workspace, cx), None);
    press_on(cx, ".show_history");
    assert_eq!(
        hear(&heard, |h| h.opened.clone()),
        [(EVENT.to_owned(), false)]
    );
}

/// A press on a name opens the person, and so does `u` for whom the selected
/// entry is about.
#[gpui::test]
fn an_entry_leads_to_its_people(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = manage_with(cx, vec![first()]);
    press(cx, "shift-h");
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    let at = drawn(cx, "kyubi.panel.manage.", ".row.0.link.1");
    click(cx, at);
    let to = "https://matrix.to/#/@user3:example.org".to_owned();
    assert_eq!(hear(&heard, |h| h.opened.clone()), [(to, false)]);
    let person = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            match ws.panel_kind(ws.layout.focused_panel()) {
                PanelKind::Person(0, person) => (person.room, person.user),
                other => panic!("a person is shown: {other:?}"),
            }
        })
    };
    assert_eq!(person(cx), (RoomKey(1), UserKey(3)));
    cx.dispatch_action(crate::actions::ActivatePanel { panel: panel.raw() });
    cx.run_until_parked();
    press(cx, "j u");
    assert_eq!(person(cx), (RoomKey(1), UserKey(4)));
}

/// While the history is shown, nothing of the room can be changed or saved
/// unseen, and what was changed before is still there after it.
#[gpui::test]
fn the_settings_wait_behind_the_history(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = manage_with(cx, vec![first()]);
    let at = super::managed(&workspace, cx).at("level.ban");
    super::select(cx, at);
    press(cx, "l shift-h");
    for action in [
        Box::new(manage::Save) as Box<dyn gpui::Action>,
        Box::new(manage::Discard),
        Box::new(manage::TakeOff),
        Box::new(crate::workspace::upgrade::actions::Upgrade),
    ] {
        cx.update(|window, cx| window.dispatch_action(action, cx));
        cx.run_until_parked();
        assert!(said(&workspace, cx).starts_with("Refused: go back from the history"));
    }
    // What the room is set to can come in meanwhile.
    deliver(&workspace, cx, room(100));
    assert!(shown(&workspace, cx).more);
    press(cx, "escape");
    assert_eq!(super::managed(&workspace, cx).changes, 1);
    assert_eq!(hear(&heard, |h| h.checked.len() + h.edited.len()), 0);
}

/// A step that fails says so, and is tried again. What was asked for and is not
/// waited for any more is stopped, and its answer changes nothing.
#[gpui::test]
fn a_read_that_fails_or_is_left(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = manage_with(cx, vec![Err(Failure::Unreadable), first()]);
    press(cx, "shift-h");
    let page = shown(&workspace, cx);
    assert!(page.failed && page.entries.is_empty());
    assert!(tree(cx).contains("The history could not be read"));
    let at = drawn(cx, "kyubi.panel.manage.", ".history.more");
    click(cx, at);
    assert_eq!(shown(&workspace, cx).entries.len(), 3);

    heard.lock().expect("no thread panicked with it").hold = true;
    press(cx, "l");
    assert!(shown(&workspace, cx).reading);
    assert!(tree(cx).contains("Reading"));
    press(cx, "b");
    assert!(said(&workspace, cx).contains("is being read"));
    press(cx, "l");
    press(cx, "escape");
    let held = std::mem::take(&mut heard.lock().expect("no thread panicked with it").held);
    assert_eq!(held.len(), 2);
    for (stop, answer) in held {
        assert!(stop.asked());
        drop(answer);
    }
    cx.run_until_parked();
    assert_eq!(snap(&workspace, cx), None);
}
