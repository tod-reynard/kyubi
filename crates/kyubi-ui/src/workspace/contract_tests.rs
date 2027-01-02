// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The accessibility contract
//! ([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#accessibility))
//! held in process, over whatever a view test draws (Q75): each test window
//! starts as one with a screen reader connected, and every frame it draws
//! is judged by the tree GPUI made for that reader, as
//! `Window::debug_a11y_tree_json` gives it. The view tests put every view
//! in every state they know of, so the contract is checked there without a
//! test of its own per view, and the workspace walk checks it after each
//! step.
//!
//! What the dump does not carry stays with the `a11y` tier
//! (`kyubi-e2e/tests/a11y.rs`): the `accessibility_id`s, and what the
//! platform's own tree makes of ours.

use std::collections::HashSet;

use gpui::{Entity, VisualTestContext, Window};
use serde_json::Value;

/// Roles a reader does not announce by name: the containers GPUI writes for
/// layout, the window, which its title names, an input's text runs, and a
/// tooltip, whose words name or describe the element it is of.
const UNNAMED: [&str; 6] = [
    "GenericContainer",
    "Window",
    "TextRun",
    "Unknown",
    "ScrollView",
    "Tooltip",
];

/// The masked fields' labels, which publish no value.
const SECRET: [&str; 2] = ["Recovery key", "Password"];

/// The made-up addresses the forms explain themselves with.
const EXAMPLES: [&str; 2] = ["@name:example.org", "#room:example.org"];

/// A string property of a node.
fn text<'a>(node: &'a Value, property: &str) -> &'a str {
    node.get("aria")
        .and_then(|aria| aria.get(property))
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// Whether the node has the accessibility action.
fn acts(node: &Value, action: &str) -> bool {
    node.pointer("/aria/on_action")
        .and_then(Value::as_array)
        .is_some_and(|actions| actions.iter().any(|a| a.as_str() == Some(action)))
}

/// The violations in one dump of GPUI's tree, each with where the element
/// was made.
pub(super) fn violations(dump: &str) -> Vec<String> {
    let dump: Value = serde_json::from_str(dump).expect("GPUI's dump is JSON");
    let Some(nodes) = dump.get("nodes").and_then(Value::as_object) else {
        return vec!["the dump has no nodes".to_owned()];
    };
    let mut found = Vec::new();
    for node in nodes.values() {
        let role = text(node, "role");
        let mut say = |what: &str| {
            let of = |key| node.get(key).and_then(Value::as_str).unwrap_or("?");
            found.push(format!(
                "{what}: {role} {} at {}",
                of("element_id"),
                of("source_location")
            ));
        };
        // An input's own runs of text.
        if node.get("synthetic").is_some() {
            continue;
        }
        // GPUI's text elements put their text in the value, and AccessKit
        // names a `Label` by it.
        let name = text(node, if role == "Label" { "value" } else { "label" });
        if !UNNAMED.contains(&role) && name.trim().is_empty() {
            say("no label");
        }
        if node.pointer("/aria/selected").is_some() && !acts(node, "Click") {
            say("a selected state and no Click");
        }
        if role == "Button" && !acts(node, "Click") {
            say("a button that nothing can press");
        }
        if let Some(keys) = node
            .pointer("/aria/keyboard_shortcut")
            .and_then(Value::as_str)
            && (keys.trim().is_empty() || keys.contains("::"))
        {
            say(&format!("the shortcut {keys:?} is no binding"));
        }
        if SECRET.contains(&name) {
            let runs = node
                .get("children")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|key| nodes.get(key.as_str()?))
                .any(|child| text(child, "role") == "TextRun");
            if runs || node.pointer("/aria/value").is_some() {
                say("a secret field publishes its value");
            }
        }
        for property in ["label", "description", "tooltip", "placeholder"] {
            if names_a_user(text(node, property)) {
                say(&format!("a Matrix identifier in its {property}"));
            }
        }
    }
    found.extend(silent_selection(&dump, nodes));
    found.extend(asked_twice(nodes));
    found
}

/// The dialogs one frame draws more than once: the same ID, which names the
/// panel, with the same words (B1844).
fn asked_twice(nodes: &serde_json::Map<String, Value>) -> Vec<String> {
    let mut seen = HashSet::new();
    let dialogs = nodes
        .values()
        .filter(|node| ["Dialog", "AlertDialog"].contains(&text(node, "role")));
    dialogs
        .filter_map(|node| {
            let id = node.get("element_id").and_then(Value::as_str)?;
            let own = id.rsplit('.').next()?;
            let again = !seen.insert((own, text(node, "label")));
            again.then(|| format!("a dialog drawn twice: {id}"))
        })
        .collect()
}

/// Roles whose selected element is the one the arrow keys are on.
const CHOSEN: [&str; 6] = [
    "ListBoxOption",
    "ListItem",
    "MenuItem",
    "Article",
    "CheckBox",
    "GridCell",
];

/// Lists whose mark no key moves: the settings editor's sections follow the
/// setting its keys are on.
const FOLLOWS: [&str; 1] = ["Sections"];

/// Lists the arrow keys do not go through while the field beside them has
/// the focus: they leave the field first.
const LEFT_FIRST: [&str; 1] = ["Settings"];

/// The nodes under `key` and itself, but for those of an element that takes
/// the keys on its own (a timeline's member list) and of a list whose mark
/// no key moves.
fn under<'a>(nodes: &'a serde_json::Map<String, Value>, key: &str) -> Vec<&'a Value> {
    let mut found = Vec::new();
    let mut open: Vec<&Value> = nodes.get(key).into_iter().collect();
    while let Some(node) = open.pop() {
        if !found.is_empty()
            && (text(node, "role") == "Complementary" || FOLLOWS.contains(&text(node, "label")))
        {
            continue;
        }
        found.push(node);
        open.extend(
            node.get("children")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|child| nodes.get(child.as_str()?)),
        );
    }
    found
}

/// The selected element among `nodes`.
fn selected<'a>(nodes: &[&'a Value]) -> Option<&'a Value> {
    nodes
        .iter()
        .find(|node| {
            CHOSEN.contains(&text(node, "role"))
                && node.pointer("/aria/selected").and_then(Value::as_bool) == Some(true)
        })
        .copied()
}

/// The selection the keys move, where a reader is told nothing of it.
///
/// Where the focus is on a container, the selected element claims to be the
/// focused one (`aria_active_descendant`). Where it is in a text field that
/// steers a list beside it, no element of the list can, and a live region
/// names the choice (`live_region::selection`).
fn silent_selection(dump: &Value, nodes: &serde_json::Map<String, Value>) -> Option<String> {
    let claimed = dump.get("active_descendant_focus");
    if !claimed.is_none_or(Value::is_null) {
        return None;
    }
    let focus = dump.get("gpui_focus")?.as_str()?;
    let focused = nodes.get(focus)?;
    let chosen = if text(focused, "role") == "TextInput" {
        // The innermost dialog or panel the field stands in, and the list
        // in it.
        let within = nodes
            .iter()
            .filter(|(_, node)| ["Dialog", "TabPanel", "Navigation"].contains(&text(node, "role")))
            .map(|(key, _)| under(nodes, key))
            .filter(|inside| inside.iter().any(|node| std::ptr::eq(*node, focused)))
            .min_by_key(Vec::len)?;
        let list = within.iter().find(|node| {
            ["ListBox", "Grid"].contains(&text(node, "role"))
                && !LEFT_FIRST.contains(&text(node, "label"))
        })?;
        let (key, _) = nodes.iter().find(|(_, node)| std::ptr::eq(*node, *list))?;
        selected(&under(nodes, key))?
    } else {
        selected(&under(nodes, focus))?
    };
    // "name, 3 of 40", of a selected entry whose label starts with the name.
    let labels = |role: &'static str| {
        let of_role = move |node: &&Value| text(node, "role") == role;
        nodes.values().filter(of_role)
    };
    let spoken = labels("Status")
        .filter_map(|node| text(node, "label").rsplit_once(", "))
        .filter(|(_, place)| place.contains(" of "))
        .any(|(name, _)| {
            CHOSEN.iter().flat_map(|role| labels(role)).any(|node| {
                node.pointer("/aria/selected").and_then(Value::as_bool) == Some(true)
                    && text(node, "label").starts_with(name)
            })
        });
    (!spoken).then(|| {
        format!(
            "the focus on {} {:?} says nothing of the selected {} at {}",
            text(focused, "role"),
            text(focused, "label"),
            text(chosen, "role"),
            chosen
                .get("source_location")
                .and_then(Value::as_str)
                .unwrap_or("?"),
        )
    })
}

/// Whether the text holds something of the shape of a Matrix identifier,
/// but for the examples.
fn names_a_user(text: &str) -> bool {
    let words = text.split(|c: char| c.is_whitespace() || c == ',');
    words
        .map(|word| word.trim_matches(['(', ')', '"', '\'', '.']))
        .filter(|word| !EXAMPLES.contains(word))
        .any(|word| {
            word.strip_prefix(['@', '!', '#'])
                .and_then(|rest| rest.split_once(':'))
                .is_some_and(|(name, server)| !name.is_empty() && server.contains('.'))
        })
}

/// Judges the frame the window drew last, once a screen reader is
/// connected.
pub(super) fn frame_holds(window: &Window) -> Result<(), String> {
    let found = window
        .debug_a11y_tree_json()
        .map_or_else(Vec::new, |dump| violations(&dump));
    if found.is_empty() {
        Ok(())
    } else {
        Err(found.join("\n"))
    }
}

fn judge(window: &Window) {
    if let Err(found) = frame_holds(window) {
        panic!("the frame breaks the accessibility contract:\n{found}");
    }
}

/// Connects a screen reader to the window and holds every frame of
/// `view`, a workspace or the stage around it, to the contract from here
/// to the end of the test.
pub(super) fn hold<V: 'static>(view: &Entity<V>, cx: &mut VisualTestContext) {
    cx.simulate_accessibility_activation();
    cx.update(|window, cx| {
        // A frame is judged when the next change comes, and the last one
        // when the test's app quits.
        window
            .observe(view, cx, |_, window, _| judge(window))
            .detach();
        let handle = window.window_handle();
        cx.on_app_quit(move |cx| {
            let _closed = handle.update(cx, |_, window, _| judge(window));
            async {}
        })
        .detach();
    });
}

/// A tree of one panel that holds the focus, with `child` in it.
fn frame(child: &Value) -> String {
    serde_json::json!({
        "gpui_focus": "panel",
        "active_descendant_focus": null,
        "nodes": {
            "panel": {
                "aria": { "role": "TabPanel", "label": "Panel" },
                "children": ["child"],
            },
            "child": child,
        },
    })
    .to_string()
}

/// Each rule finds the element that breaks it, and a sound element breaks
/// none.
#[test]
fn each_rule_finds_what_breaks_it() {
    let found = |child: Value| {
        let mut found = violations(&frame(&child));
        assert!(found.len() < 2, "one rule each: {found:?}");
        found.pop().unwrap_or_default()
    };
    let click = serde_json::json!(["Click"]);
    let sound = found(serde_json::json!({
        "aria": { "role": "Button", "label": "Send", "on_action": click },
    }));
    assert_eq!(sound, "");
    for (aria, broken) in [
        (
            serde_json::json!({ "role": "Button", "label": " ", "on_action": click }),
            "no label",
        ),
        (
            serde_json::json!({ "role": "Button", "label": "Send" }),
            "nothing can press",
        ),
        (
            serde_json::json!({ "role": "Tab", "label": "Rooms", "selected": true }),
            "no Click",
        ),
        (
            serde_json::json!({ "role": "Group", "label": "Send", "keyboard_shortcut": "a::B" }),
            "no binding",
        ),
        (
            serde_json::json!({ "role": "TextInput", "label": "Password", "value": "secret" }),
            "publishes its value",
        ),
        (
            serde_json::json!({ "role": "Group", "label": "Ask (@alice:example.org)" }),
            "a Matrix identifier in its label",
        ),
        (
            serde_json::json!({
                "role": "ListItem", "label": "Room", "selected": true, "on_action": click,
            }),
            "says nothing of the selected ListItem",
        ),
    ] {
        let said = found(serde_json::json!({ "aria": aria }));
        assert!(said.contains(broken), "{broken}: {said}");
    }
}

/// One question stands once in a panel, and may stand in two panels.
#[test]
fn a_dialog_is_drawn_once() {
    let judged = |second: &str| {
        let dialog = |id: &str| {
            serde_json::json!({
                "element_id": id,
                "aria": { "role": "AlertDialog", "label": "Delete 2 messages?" },
            })
        };
        let dump = serde_json::json!({
            "nodes": { "one": dialog("group.body.deleting-3"), "two": dialog(second) },
        });
        violations(&dump.to_string()).len()
    };
    assert_eq!(judged("group.deleting-3"), 1);
    assert_eq!(judged("group.deleting-4"), 0);
}

/// A list steered from a field is told of by a live region that names the
/// selected entry, and by no other text.
#[test]
fn a_steered_list_needs_its_choice_spoken() {
    let judged = |status: &str| {
        let dump = serde_json::json!({
            "gpui_focus": "field",
            "nodes": {
                "dialog": {
                    "aria": { "role": "Dialog", "label": "Palette" },
                    "children": ["field", "list", "status"],
                },
                "field": { "aria": { "role": "TextInput", "label": "Filter" } },
                "list": {
                    "aria": { "role": "ListBox", "label": "Commands" },
                    "children": ["entry"],
                },
                "entry": { "aria": {
                    "role": "ListBoxOption", "label": "Find a room", "selected": true,
                    "on_action": ["Click"],
                } },
                "status": { "aria": { "role": "Status", "label": status } },
            },
        });
        violations(&dump.to_string()).len()
    };
    assert_eq!(judged("Find a room, 1 of 3"), 0);
    assert_eq!(judged("Open settings, 1 of 3"), 1);
    assert_eq!(judged("Selection"), 1);
}
