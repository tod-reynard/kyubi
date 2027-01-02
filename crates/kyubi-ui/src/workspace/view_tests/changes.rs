// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of changes of the room in a timeline (`workspace/changes.rs`,
//! D1030, D1031, D1033): several in a row are one line that opens, a change opens
//! to what differs, the two settings do what they say, for a room too, and
//! no label, snapshot or status line holds a Matrix identifier.

use std::sync::Arc;

use eyeball_im::VectorDiff;
use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_feature_api::host::HostRequest;
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::actor::{AccountEvent, AccountState};
use kyubi_matrix::account::changes::{DELETION, Deed, Deleter, Swap, Was, What};
use kyubi_matrix::account::edits::{Done, Unsent};
use kyubi_matrix::account::focused::{FocusEvent, FocusTarget};
use kyubi_matrix::account::room_settings::RoomSettingValues;
use kyubi_matrix::account::rows::{
    RoomKey, RootSummary, RowContent, RowKey, RowSource, RowThread, SendFailure, Shield,
    TimelineRow, UserKey,
};
use kyubi_matrix::account::threads::{ThreadEvent, ThreadKey};
use kyubi_matrix::storage::AcctId;
use serde_json::json;

use super::super::change_actions::ToggleFold;
use super::super::page_turns::AskedBy;
use super::super::people::tests::person;
use super::super::rich_text_actions::ToggleDetails;
use super::super::{PanelKind, Workspace};
use super::row_notes::shielded;
use super::source::{message, reset, shown, shown_by, status};
use super::{Threaded, change, message_row};
use crate::a11y::Pressables;
use crate::accounts;
use crate::snapshot::{ModelSnap, RowSnap};

const HOST: &str = "example.org";

/// Row `key`, which `user` did, whose event is `json`.
pub(super) fn done(
    key: u64,
    user: u64,
    event_type: &str,
    what: What,
    json: &serde_json::Value,
) -> TimelineRow {
    let base = message(key);
    let source = base.source.as_deref().map(|source| RowSource {
        original: Some(Arc::from(json.to_string())),
        encrypted: false,
        ..source.clone()
    });
    TimelineRow {
        sender: Some(UserKey(user)),
        sender_name: format!("P{user}"),
        sender_id: Some(format!("@p{user}:{HOST}")),
        time: Some(1_766_000_000_000),
        content: change(event_type, what),
        source: source.map(Arc::new),
        ..base
    }
}

fn member(key: u64, user: u64, deed: Deed) -> TimelineRow {
    let who = person(user, Some(&format!("P{user}")), &format!("@p{user}:{HOST}"));
    let what = What::Member {
        who,
        deed,
        reason: None,
    };
    let json = json!({
        "content": {"membership": "join", "displayname": format!("P{user}")},
        "unsigned": {"prev_content": {"membership": "invite", "displayname": format!("P{user}")}},
    });
    done(key, user, "m.room.member", what, &json)
}

fn topic(key: u64) -> TimelineRow {
    let what = What::Value(Swap {
        before: Was::Set("Tea".into()),
        after: Some("Coffee".into()),
    });
    let json = json!({
        "content": {"topic": "Coffee"},
        "unsigned": {"prev_content": {"topic": "Tea"}},
    });
    done(key, 1, "m.room.topic", what, &json)
}

/// A message, two people who join and one who leaves, a message, a topic.
fn some() -> Vec<TimelineRow> {
    vec![
        message_row(1, false),
        member(2, 2, Deed::Joined),
        member(3, 3, Deed::Joined),
        member(4, 4, Deed::Left),
        message_row(5, false),
        topic(6),
    ]
}

fn rows(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<RowSnap> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Timeline { rows, .. } | ModelSnap::Event { rows, .. }) => rows,
            _ => Vec::new(),
        }
    })
}

/// What each row that is a change says, and what of it is open.
fn changes(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Vec<(u64, Option<String>, Vec<&'static str>)> {
    rows(workspace, cx)
        .into_iter()
        .filter(|row| ![1, 5].contains(&row.key))
        .map(|row| {
            let details = row.rich.map_or_else(Vec::new, |rich| rich.details);
            (row.key, row.text, details)
        })
        .collect()
}

pub(super) fn selected(
    workspace: &Entity<Workspace>,
    panel: u64,
    cx: &mut VisualTestContext,
) -> Option<u64> {
    cx.update(|_, cx| {
        let ui = workspace.read(cx).timeline_ui.get(&panel)?;
        ui.selected.map(|key| key.0)
    })
}

pub(super) fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
}

pub(super) fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
    draw(cx);
}

fn drawn(cx: &mut VisualTestContext, selector: String) -> bool {
    cx.debug_bounds(selector.leak()).is_some()
}

const RUN: &str = "P2 and P3 joined \u{b7} P4 left";

/// Several changes in a row are one line, which says what they did and is
/// one row to the keys. `z a` gives each its line and folds them again, and
/// then the run is selected, whichever of them was.
#[gpui::test]
fn a_run_of_changes_folds_and_opens(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, some());
    draw(cx);
    let run = |details| (2, Some(RUN.to_owned()), details);
    let last = (
        6,
        Some("P1 changed the topic to \u{201c}Coffee\u{201d}".to_owned()),
        vec!["closed"],
    );
    let folded = vec![
        run(vec!["closed"]),
        (3, None, vec![]),
        (4, None, vec![]),
        last.clone(),
    ];
    assert_eq!(changes(&workspace, cx), folded);
    keys(cx, "escape shift-g");
    assert_eq!(selected(&workspace, panel, cx), Some(6));
    keys(cx, "k k");
    assert_eq!(
        selected(&workspace, panel, cx),
        Some(2),
        "one step over a run"
    );
    keys(cx, "z a");
    let line = |key, text: &str| (key, Some(text.to_owned()), vec!["closed"]);
    assert_eq!(
        changes(&workspace, cx),
        [
            (2, Some("P2 joined".to_owned()), vec!["open", "closed"]),
            line(3, "P3 joined"),
            line(4, "P4 left"),
            last,
        ]
    );
    keys(cx, "j j");
    assert_eq!(selected(&workspace, panel, cx), Some(4));
    keys(cx, "z a");
    assert_eq!(changes(&workspace, cx), folded);
    assert_eq!(selected(&workspace, panel, cx), Some(2));
    // A line that is no run, and a message, have nothing to fold.
    for key in [6, 5] {
        cx.dispatch_action(ToggleFold {
            panel: Some(panel),
            row: Some(key),
        });
        assert_eq!(
            status(&workspace, cx).as_deref(),
            Some("Refused: that is no line of several changes")
        );
    }
}

/// `g d` on a change shows what differs, on a closed run each of its
/// changes; a press on the line does the same as the key.
#[gpui::test]
fn a_change_opens_to_what_differs(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, some());
    draw(cx);
    keys(cx, "escape shift-g g d");
    assert_eq!(changes(&workspace, cx)[3].2, ["open"]);
    assert!(drawn(cx, format!("change-{panel}-6-line-0")));
    assert!(!drawn(cx, format!("change-{panel}-6-line-1")));
    keys(cx, "g d");
    assert_eq!(changes(&workspace, cx)[3].2, ["closed"]);
    assert!(!drawn(cx, format!("change-{panel}-6-difference")));
    let press = |cx: &mut VisualTestContext, id: &str| {
        let id = format!("kyubi.panel.timeline.{panel}.row.{id}");
        let at = cx.update(|window, cx| {
            Pressables::drawn(window, cx)
                .iter()
                .find(|d| d.id == id)
                .map(|d| d.bounds.center())
        });
        let at = at.unwrap_or_else(|| panic!("{id} is drawn"));
        cx.simulate_mouse_move(at, None, gpui::Modifiers::default());
        draw(cx);
        cx.simulate_click(at, gpui::Modifiers::default());
        cx.run_until_parked();
        draw(cx);
    };
    press(cx, "6.change");
    assert_eq!(changes(&workspace, cx)[3].2, ["open"]);
    // The run opens first, then a change of it.
    keys(cx, "k k g d");
    assert_eq!(changes(&workspace, cx)[0].2, ["open", "closed"]);
    press(cx, "3.change");
    assert_eq!(changes(&workspace, cx)[1].2, ["open"]);
    assert!(drawn(cx, format!("change-{panel}-3-line-0")));
    press(cx, "2.fold");
    assert_eq!(changes(&workspace, cx)[0].2, ["closed"]);
}

/// A change with more than a few lines shows the first of them and a button
/// for the rest.
#[gpui::test]
fn a_long_difference_is_cut_until_asked(cx: &mut TestAppContext) {
    let content: serde_json::Map<String, serde_json::Value> =
        (0..20).map(|n| (format!("key{n:02}"), json!(n))).collect();
    let json = json!({"content": content});
    let (workspace, cx, panel) = shown(
        cx,
        vec![done(6, 1, "com.example.state", What::Other, &json)],
    );
    draw(cx);
    keys(cx, "escape shift-g g d");
    assert!(drawn(cx, format!("change-{panel}-6-line-5")));
    assert!(!drawn(cx, format!("change-{panel}-6-line-6")));
    cx.dispatch_action(ToggleDetails {
        panel: Some(panel),
        row: Some(6),
        details: Some(1),
    });
    draw(cx);
    assert!(drawn(cx, format!("change-{panel}-6-line-19")));
    assert_eq!(
        changes(&workspace, cx),
        [(
            6,
            Some("P1 changed com.example.state".to_owned()),
            vec!["open"]
        )]
    );
}

/// D1098: of an encrypted change without its key, what opens says so and
/// lists none of the ciphertext.
#[gpui::test]
fn a_locked_change_lists_no_ciphertext(cx: &mut TestAppContext) {
    let json = json!({"content": {"algorithm": "a", "ciphertext": "b", "session_id": "c"}});
    let (workspace, cx, panel) = shown(cx, vec![done(6, 1, "m.room.name", What::Locked, &json)]);
    draw(cx);
    keys(cx, "escape shift-g g d");
    assert!(drawn(cx, format!("change-{panel}-6-difference")));
    assert!(!drawn(cx, format!("change-{panel}-6-line-0")));
    let line = "P1 changed the name; it is encrypted, and can\u{2019}t be read here";
    assert_eq!(
        changes(&workspace, cx),
        [(6, Some(line.to_owned()), vec!["open"])]
    );
}

/// A way to a change that is folded away opens its run and selects it.
#[gpui::test]
fn a_way_to_a_folded_change_opens_its_run(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, some());
    draw(cx);
    let found = workspace.update(cx, |ws, cx| {
        let at = ws.layout.focused_panel();
        ws.select_key(at, RowKey(3), AskedBy::Press, cx)
    });
    draw(cx);
    assert!(found);
    assert_eq!(selected(&workspace, panel, cx), Some(3));
    assert_eq!(changes(&workspace, cx)[0].2, ["open", "closed"]);
}

/// An older change that joins the run becomes its line, and the selection
/// goes there with it.
#[gpui::test]
fn older_changes_take_the_selection_along(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, some()[1..].to_vec());
    draw(cx);
    keys(cx, "escape shift-g k k");
    assert_eq!(selected(&workspace, panel, cx), Some(2));
    let mut more = vec![member(9, 9, Deed::Joined)];
    more.extend_from_slice(&some()[1..]);
    reset(&workspace, cx, more);
    draw(cx);
    assert_eq!(selected(&workspace, panel, cx), Some(9));
    assert_eq!(
        changes(&workspace, cx)[0].1.as_deref(),
        Some("P9, P2 and P3 joined \u{b7} P4 left")
    );
}

/// The settings of the room as its actor gives them, `None` for those of
/// the account.
pub(super) fn set(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    values: Vec<(&str, serde_json::Value)>,
) {
    let values: Vec<(String, Option<serde_json::Value>)> = values
        .into_iter()
        .map(|(key, value)| (format!("messages.timeline.{key}"), Some(value)))
        .collect();
    workspace.update_in(cx, |ws, _, cx| {
        let handle = Arc::clone(&ws.accounts.first().expect("the account").handle);
        let event = AccountEvent::RoomSettings {
            room: RoomKey(1),
            values: RoomSettingValues(values),
            in_thread: RoomSettingValues(Vec::new()),
        };
        let syncing = AccountState::Syncing;
        ws.features
            .before_event(0, "acct-test", &handle, syncing, &event, cx);
        ws.rows_shown_changed(0, cx);
        cx.notify();
    });
    cx.run_until_parked();
    draw(cx);
}

/// What the two settings say is what is drawn: memberships not at all, a
/// type hidden, and a type on lines of its own.
#[gpui::test]
fn the_settings_do_what_they_say(cx: &mut TestAppContext) {
    cx.update(|cx| crate::features::install(Modules::collect(), cx));
    let (workspace, cx, panel) = shown(cx, some());
    draw(cx);
    let said = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        changes(workspace, cx)
            .into_iter()
            .filter_map(|(key, text, _)| text.map(|_| key))
            .collect::<Vec<_>>()
    };
    assert_eq!(said(&workspace, cx), [2, 6]);
    keys(cx, "escape shift-g k k");
    assert_eq!(selected(&workspace, panel, cx), Some(2));
    set(
        &workspace,
        cx,
        vec![("show_membership_events", json!(false))],
    );
    assert_eq!(said(&workspace, cx), [6]);
    assert!(!drawn(cx, format!("row-{panel}-2-frame")));
    assert_ne!(selected(&workspace, panel, cx), Some(2));
    set(
        &workspace,
        cx,
        vec![(
            "event_visibility",
            json!({"m.room.member": "shown", "m.room.topic": "hidden"}),
        )],
    );
    assert_eq!(said(&workspace, cx), [2, 3, 4]);
    // An entry that names no look is none.
    set(
        &workspace,
        cx,
        vec![("event_visibility", json!({"m.room.topic": "loud"}))],
    );
    assert_eq!(said(&workspace, cx), [2, 6]);
}

/// A change is no message: it is not answered, and nothing opens for it.
#[gpui::test]
fn a_change_is_not_answered(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, some());
    draw(cx);
    keys(cx, "escape shift-g");
    let refused = Some("Refused: that is a change of the room, not a message".to_owned());
    cx.dispatch_action(accounts::Reply);
    assert_eq!(status(&workspace, cx), refused);
    cx.update(|_, cx| {
        let ui = workspace.read(cx).timeline_ui.get(&panel);
        assert!(ui.is_some_and(|ui| ui.reply_to.is_none()));
    });
    cx.dispatch_action(accounts::PickReaction);
    assert_eq!(status(&workspace, cx), refused);
}

/// Nothing that leaves the window says who or where by an identifier: not
/// what a change says, not its label, not its lines'.
#[gpui::test]
fn no_label_holds_an_identifier(cx: &mut TestAppContext) {
    let aliases = json!({
        "content": {"alias": "#tea:example.org", "alt_aliases": ["#cup:example.org"]},
        "unsigned": {"prev_content": {"alias": "#pot:example.org"}},
    });
    let unnamed = {
        let mut row = member(3, 3, Deed::Joined);
        row.sender_name = "@p3:example.org".to_owned();
        row.sender_id = None;
        row.content = change(
            "m.room.member",
            What::Member {
                who: person(3, None, "@p3:example.org"),
                deed: Deed::Joined,
                reason: None,
            },
        );
        row
    };
    let address = What::Value(Swap {
        before: Was::Set("#pot:example.org".into()),
        after: Some("#tea:example.org".into()),
    });
    let made = vec![
        unnamed,
        message_row(5, false),
        done(6, 1, "m.room.canonical_alias", address, &aliases),
    ];
    let (workspace, cx, _panel) = shown(cx, made);
    draw(cx);
    keys(cx, "escape shift-g g d k k g d");
    for (key, text, open) in changes(&workspace, cx) {
        assert_eq!(open, ["open"], "{key}");
        let text = text.expect("a line");
        assert!(!text.contains(HOST), "{text}");
    }
    let tree = cx.update(|window, _| window.debug_a11y_tree_json());
    let tree = tree.expect("a tree");
    for label in [
        "changed the main address from an address",
        "alias: an identifier, before: an identifier",
    ] {
        assert!(tree.contains(label), "{label}: {tree}");
    }
    assert!(!tree.contains(HOST), "{tree}");
}

/// An event panel gives each change a line of its own, and draws a type
/// that is hidden only where it is what the panel was opened on.
#[gpui::test]
fn an_event_panel_shows_changes(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, some());
    draw(cx);
    workspace.update_in(cx, |ws, window, cx| {
        let from = ws.panel_numbered(panel).expect("the timeline");
        ws.open_focused(
            from,
            0,
            RoomKey(1),
            FocusTarget::Pinned(RowKey(3)),
            window,
            cx,
        );
    });
    cx.run_until_parked();
    let focus = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_kind(ws.layout.focused_panel()) {
            PanelKind::Event(_, _, focus) => focus,
            _ => panic!("an event panel"),
        }
    });
    workspace.update(cx, |ws, cx| {
        let event = FocusEvent::Rows {
            focus,
            rows: some(),
            target: Some(RowKey(3)),
        };
        ws.focused.apply(0, event);
        cx.notify();
    });
    cx.run_until_parked();
    draw(cx);
    let texts: Vec<_> = changes(&workspace, cx)
        .into_iter()
        .filter_map(|(key, text, _)| text.map(|text| (key, text)))
        .collect();
    let line = |key, text: &str| (key, text.to_owned());
    assert_eq!(
        texts,
        [
            line(2, "P2 joined"),
            line(3, "P3 joined"),
            line(4, "P4 left"),
            line(6, "P1 changed the topic to \u{201c}Coffee\u{201d}"),
        ]
    );
    keys(cx, "g d");
    assert_eq!(changes(&workspace, cx)[1].2, ["open"]);
}

/// The message `key` by `user`, which `by` deleted.
pub(super) fn deleted(key: u64, user: u64, by: &Deleter<u64>, reason: Option<&str>) -> TimelineRow {
    let by = match by {
        Deleter::Author => Deleter::Author,
        Deleter::Other(by) => {
            let name = format!("P{by}");
            Deleter::Other(person(*by, Some(&name), &format!("@p{by}:{HOST}")))
        }
        Deleter::Unsaid => Deleter::Unsaid,
        Deleter::Awaited => Deleter::Awaited,
        Deleter::Refused => Deleter::Refused,
    };
    let what = What::Message {
        by,
        reason: reason.map(Into::into),
    };
    TimelineRow {
        own: user == ME,
        ..done(key, user, DELETION, what, &json!({"content": {}}))
    }
}

/// Who wrote what is the account's own here.
pub(super) const ME: u64 = 9;

/// A message, one of the account's own that a moderator deleted, two that
/// others deleted themselves, a message, and one the account deleted.
fn with_deleted() -> Vec<TimelineRow> {
    vec![
        message_row(1, false),
        deleted(2, ME, &Deleter::Other(3), Some("off topic")),
        deleted(3, 2, &Deleter::Author, None),
        deleted(4, 2, &Deleter::Author, None),
        message_row(5, false),
        deleted(6, ME, &Deleter::Author, None),
    ]
}

/// What each deleted message says that is drawn.
fn said(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<(u64, String)> {
    changes(workspace, cx)
        .into_iter()
        .filter_map(|(key, text, _)| Some((key, text?)))
        .collect()
}

const MODERATED: &str = "P3 deleted this message: \u{201c}off topic\u{201d}";

/// D1033: by default only one's own message that somebody else deleted
/// leaves a line; with `all` every one does, and that one does not fold
/// with its neighbours; with `none` nothing does.
#[gpui::test]
fn deleted_messages_are_shown_as_the_setting_says(cx: &mut TestAppContext) {
    cx.update(|cx| crate::features::install(Modules::collect(), cx));
    let (workspace, cx, panel) = shown(cx, with_deleted());
    draw(cx);
    let line = |key, text: &str| (key, text.to_owned());
    assert_eq!(said(&workspace, cx), [line(2, MODERATED)]);
    assert!(drawn(cx, format!("row-{panel}-2-avatar")));
    let to = |cx: &mut VisualTestContext, value: &str| {
        set(
            &workspace,
            cx,
            vec![("show_deleted_messages", json!(value))],
        );
        draw(cx);
    };
    to(cx, "all");
    let all = [
        line(2, MODERATED),
        line(3, "P2 deleted 2 messages"),
        line(6, "Message deleted"),
    ];
    assert_eq!(said(&workspace, cx), all);
    // The run has no sender's head; one that stands by itself has.
    assert!(!drawn(cx, format!("row-{panel}-3-avatar")));
    assert!(drawn(cx, format!("row-{panel}-6-avatar")));
    // Opened, each says whose it was, and there is nothing more to open.
    keys(cx, "escape shift-g k k z a");
    let each = "P2 deleted a message".to_owned();
    assert_eq!(
        changes(&workspace, cx)[1..3],
        [
            (3, Some(each.clone()), vec!["open"]),
            (4, Some(each), vec![]),
        ]
    );
    keys(cx, "j g d");
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: the message has no details to open")
    );
    to(cx, "none");
    assert_eq!(said(&workspace, cx), []);
    to(cx, "own");
    assert_eq!(said(&workspace, cx), [line(2, MODERATED)]);
    // A value that names no choice is none, so the account's holds.
    to(cx, "some");
    assert_eq!(said(&workspace, cx), [line(2, MODERATED)]);
}

/// The row of a deleted message at the place of the one on screen keeps the
/// rows below it where they are but for the height it lost, and the
/// selection where it was if the row is still drawn.
#[gpui::test]
fn a_message_deleted_on_screen_keeps_its_place(cx: &mut TestAppContext) {
    cx.update(|cx| crate::features::install(Modules::collect(), cx));
    let before: Vec<TimelineRow> = (1..=40).map(|key| message_row(key, false)).collect();
    let (workspace, cx, panel) = shown(cx, before);
    set(
        &workspace,
        cx,
        vec![("show_deleted_messages", json!("all"))],
    );
    keys(cx, "escape shift-g k k k");
    assert_eq!(selected(&workspace, panel, cx), Some(37));
    let top = |cx: &mut VisualTestContext, key: u64| {
        let name = format!("row-{panel}-{key}-frame").leak();
        cx.debug_bounds(name).map(|bounds| bounds.top())
    };
    let last = top(cx, 40).expect("the newest is drawn");
    let set = VectorDiff::Set {
        index: 36,
        value: deleted(37, 1, &Deleter::Author, None),
    };
    super::source::apply(&workspace, cx, vec![set]);
    draw(cx);
    assert_eq!(selected(&workspace, panel, cx), Some(37));
    let line = (37, "Message deleted".to_owned());
    assert!(said(&workspace, cx).contains(&line));
    assert_eq!(top(cx, 40), Some(last), "the newest did not move");
}

/// A message that began a thread leaves its line whatever the setting says,
/// and the line under it opens the thread.
#[gpui::test]
fn a_deleted_root_still_leads_to_its_thread(cx: &mut TestAppContext) {
    cx.update(|cx| crate::features::install(Modules::collect(), cx));
    let mut root = deleted(2, 2, &Deleter::Author, None);
    root.thread = Some(RowThread::Root(Arc::new(RootSummary {
        thread: ThreadKey(7),
        replies: 3,
        latest: None,
        info: None,
    })));
    let rows = vec![
        message_row(1, false),
        root,
        deleted(3, 2, &Deleter::Author, None),
    ];
    let threaded = Threaded {
        acct: AcctId::new_random(),
        resolved: Arc::default(),
        sends: Arc::default(),
    };
    let (workspace, cx, panel) = shown_by(cx, Arc::new(threaded), rows);
    set(
        &workspace,
        cx,
        vec![("show_deleted_messages", json!("none"))],
    );
    draw(cx);
    assert_eq!(said(&workspace, cx), [(2, "Message deleted".to_owned())]);
    workspace.update(cx, |ws, cx| {
        super::switches::account(ws, "threads", super::switches::ON);
        cx.notify();
    });
    draw(cx);
    let row = format!(".{panel}.row.2.thread");
    // The line under it is there to press. A press is the module's action,
    // which selects the row and asks for this.
    let _at = super::super::context_menu_tests::drawn(cx, "kyubi.panel.timeline", &row);
    keys(cx, "escape shift-g");
    assert_eq!(selected(&workspace, panel, cx), Some(2));
    let opened = workspace.update_in(cx, |ws, window, cx| {
        ws.host_request(HostRequest::OpenThread, panel, window, cx)
    });
    assert!(opened.is_ok(), "not refused");
    cx.run_until_parked();
    let kind = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    });
    assert_eq!(kind, PanelKind::Thread(0, RoomKey(1), ThreadKey(7)));
}

/// B1185: a message whose deletion the homeserver refused is still there for
/// everybody else, so it has its line with every setting, and its menu both
/// ways out.
#[gpui::test]
fn a_deletion_that_failed_keeps_its_line(cx: &mut TestAppContext) {
    cx.update(|cx| crate::features::install(Modules::collect(), cx));
    let mut row = deleted(2, ME, &Deleter::Refused, None);
    if let Some(source) = row.source.as_mut().map(Arc::make_mut) {
        source.unsent = Some(Unsent {
            done: Done::Deleted,
            failed: Some(SendFailure::Other),
        });
    }
    let (workspace, cx, _panel) = shown(cx, vec![message_row(1, false), row]);
    for value in ["own", "all", "none"] {
        set(
            &workspace,
            cx,
            vec![("show_deleted_messages", json!(value))],
        );
        draw(cx);
        let line = (2, "Message not deleted".to_owned());
        assert_eq!(said(&workspace, cx), [line], "{value}");
    }
    let at = super::super::context_menu_tests::drawn(cx, "kyubi.panel.timeline.", ".row.2");
    super::super::context_menu_tests::right_click(cx, at);
    let entries = super::super::context_menu_tests::entries(&workspace, cx);
    assert_eq!(entries[..2], ["send_again", "give_up"]);
}

/// A deleted message is not answered, has no buttons, and its menu offers
/// what is left: its link, its source and its sender.
#[gpui::test]
fn a_deleted_message_is_not_answered(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, with_deleted()[..2].to_vec());
    draw(cx);
    keys(cx, "escape shift-g");
    assert_eq!(selected(&workspace, panel, cx), Some(2));
    assert!(!drawn(cx, format!("row-buttons-{panel}-2")));
    let refused = Some("Refused: that message was deleted".to_owned());
    cx.dispatch_action(accounts::Reply);
    assert_eq!(status(&workspace, cx), refused);
    cx.dispatch_action(accounts::PickReaction);
    assert_eq!(status(&workspace, cx), refused);
    let at = super::super::context_menu_tests::drawn(cx, "kyubi.panel.timeline.", ".row.2");
    super::super::context_menu_tests::right_click(cx, at);
    let entries = super::super::context_menu_tests::entries(&workspace, cx);
    for offered in ["link", "source", "profile"] {
        assert!(entries.contains(&offered), "{offered}: {entries:?}");
    }
    for refused in ["reply", "react", "copy", "edit", "delete", "details", "pin"] {
        assert!(!entries.contains(&refused), "{refused}: {entries:?}");
    }
    let tree = cx.update(|window, _| window.debug_a11y_tree_json());
    let tree = tree.expect("a tree");
    assert!(tree.contains("P3 deleted this message"), "{tree}");
    assert!(!tree.contains(HOST), "{tree}");
}

/// A thread panel follows the setting too, with a line for each.
#[gpui::test]
fn a_thread_panel_shows_deleted_messages(cx: &mut TestAppContext) {
    let (workspace, cx, _panel) = shown(cx, vec![message_row(1, false)]);
    workspace.update_in(cx, |ws, window, cx| {
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, RoomKey(1), ThreadKey(7), window, cx);
        let values = with_deleted().into_iter().collect();
        ws.threads.apply(
            0,
            ThreadEvent::Timeline {
                room: RoomKey(1),
                thread: ThreadKey(7),
                diffs: vec![VectorDiff::Reset { values }],
            },
        );
        ws.data_revision += 1;
        cx.notify();
    });
    cx.run_until_parked();
    draw(cx);
    let texts = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(ModelSnap::Thread { rows, .. }) => rows
                    .into_iter()
                    .filter(|row| ![1, 5].contains(&row.key))
                    .map(|row| (row.key, row.text))
                    .collect::<Vec<_>>(),
                _ => Vec::new(),
            }
        })
    };
    assert_eq!(texts(cx), [(2, Some(MODERATED.to_owned()))]);
}

/// B1773: what a change says starts where a message's text does, and its
/// time and its shield (D1409) end where a message's do, in the usual look,
/// further apart and on cards, in a room's panel.
#[gpui::test]
fn a_change_has_the_edges_of_a_message(cx: &mut TestAppContext) {
    use super::super::stage_tests::Config;
    use crate::settings::SettingsGlobal;

    for look in [
        "",
        r#""appearance.shape.spacing": 200"#,
        r#""appearance.shape.message_cards": true"#,
        r#""appearance.shape.message_cards": true, "appearance.shape.lines": 4"#,
        r#""appearance.shape.message_cards": true, "appearance.shape.card_padding": 20"#,
    ] {
        let config = Config::new(&[]);
        config.write("settings.jsonc", &format!("{{ {look} }}"));
        let settings = config.load();
        cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
        let mut said = message_row(1, false);
        said.time = Some(1_766_000_000_000);
        said.source = Some(shielded(Shield::Red("sent in clear")));
        let mut named = topic(2);
        named.source.clone_from(&said.source);
        let RowContent::Change(what) = &mut named.content else {
            panic!("a change");
        };
        Arc::make_mut(what).guarded = true;
        let (workspace, cx, panel) = shown(cx, vec![said, named]);
        workspace.update_in(cx, Workspace::apply_appearance);
        draw(cx);
        let mut edges = |part: &str| {
            [1, 2].map(|key| {
                let selector = format!("row-{panel}-{key}-{part}");
                cx.debug_bounds(selector.leak())
                    .unwrap_or_else(|| panic!("{look}: row {key} has its {part}"))
            })
        };
        let [message, change] = edges("words").map(|at| f32::from(at.left()));
        assert!(
            (message - change).abs() <= 1.,
            "{look}: {message}, {change}"
        );
        for part in ["time", "shield"] {
            let [message, change] = edges(part).map(|at| f32::from(at.right()));
            assert!(
                (message - change).abs() <= 1.,
                "{look}: {part}, {message}, {change}"
            );
        }
    }
}
