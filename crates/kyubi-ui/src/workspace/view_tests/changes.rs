// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of changes of the room in a timeline (`workspace/changes.rs`,
//! D1030, D1031): several in a row are one line that opens, a change opens
//! to what differs, the two settings do what they say, for a room too, and
//! no label, snapshot or status line holds a Matrix identifier.

use std::sync::Arc;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::actor::{AccountEvent, AccountState};
use kyubi_matrix::account::changes::{Deed, Swap, Was, What};
use kyubi_matrix::account::focused::{FocusEvent, FocusTarget};
use kyubi_matrix::account::room_settings::RoomSettingValues;
use kyubi_matrix::account::rows::{RoomKey, RowKey, RowSource, TimelineRow, UserKey};
use serde_json::json;

use super::super::change_actions::ToggleFold;
use super::super::page_turns::AskedBy;
use super::super::people::tests::person;
use super::super::rich_text_actions::ToggleDetails;
use super::super::{PanelKind, Workspace};
use super::source::{message, reset, shown, status};
use super::{change, message_row};
use crate::a11y::Pressables;
use crate::accounts;
use crate::snapshot::{ModelSnap, RowSnap};

const HOST: &str = "example.org";

/// Row `key`, which `user` did, whose event is `json`.
fn done(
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

fn selected(workspace: &Entity<Workspace>, panel: u64, cx: &mut VisualTestContext) -> Option<u64> {
    cx.update(|_, cx| {
        let ui = workspace.read(cx).timeline_ui.get(&panel)?;
        ui.selected.map(|key| key.0)
    })
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
}

fn keys(cx: &mut VisualTestContext, keys: &str) {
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
fn set(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    values: Vec<(&str, serde_json::Value)>,
) {
    let values: Vec<(String, Option<serde_json::Value>)> = values
        .into_iter()
        .map(|(key, value)| (format!("timeline.{key}"), Some(value)))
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
