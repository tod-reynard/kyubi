// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The accessibility tier
//! ([testing-and-automation.md](../../../docs/testing-and-automation.md#the-os-accessibility-channel)):
//! the `kyubi` automation build in a live window on the `empty` fixture,
//! read through GPUI's own accessibility tree (`kyubi-ctl a11y dump`) and
//! the operating system's (`kyubi-ctl a11y find|press|set-value`, xa11y
//! over UI Automation or AT-SPI).
//!
//! - **The accessibility contract test** opens every view and holds
//!   GPUI's tree to the contract in ui-and-keyboard.md, Accessibility:
//!   every node with a role a reader announces has a label, and on Windows
//!   every `accessibility_id` the OS tree reports follows kyubi's scheme,
//!   holds no identifier and is unique in the window. It also reads
//!   which-key's hints while a key sequence is pending, and checks that
//!   the setting `settings_editor::SelectNext` selects is the tree's active
//!   descendant. The GUI tier runs the same [`contract`] over the views
//!   that need accounts.
//! - **The smoke test** (Q88 on Windows, Q89 on Linux) checks that a fresh
//!   window, never brought to the front, exposes a populated tree with the
//!   expected IDs (role and name pairs on Linux), that pressing a palette
//!   entry (UIA `SelectionItem.Select`) reaches its Click handler and runs
//!   its action, and that
//!   `ValuePattern.SetValue` reaches gpui-base's input (the palette query
//!   filters).
//!
//! Both are `#[ignore]`d; `just e2e` runs them in its `a11y` tier with the
//! `kyubi-ctl` binary in `KYUBI_E2E_CTL`. Without it a test fails; it never
//! passes vacuously.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

// The GUI tier's sanctioned blocking wait (rust.md, Sanctioned sites).
use super::gui::pause;

/// `kyubi-ctl` for one instance of the `empty` fixture.
struct Ctl {
    exe: PathBuf,
    instance: String,
    root: Option<PathBuf>,
}

impl Ctl {
    fn launch(name: &str) -> Self {
        let exe = std::env::var_os("KYUBI_E2E_CTL")
            .map(PathBuf::from)
            .expect("KYUBI_E2E_CTL should name the kyubi-ctl binary `just e2e` built");
        let mut ctl = Self {
            exe,
            instance: format!("{name}-{}", std::process::id()),
            root: None,
        };
        // Minimized: the window never comes to the front, which is what
        // Q88 asks about, and what a developer's desktop needs. Xvfb has no
        // window manager, so a minimized window there never draws and the
        // endpoint never answers; the Linux CI job sets
        // `KYUBI_E2E_WINDOW=shown` (Q89's probe launches the same way).
        let window = std::env::var("KYUBI_E2E_WINDOW").unwrap_or_else(|_| "minimized".to_owned());
        let launched = ctl.run(&["launch", "--window", &window, "--timeout", "120"]);
        ctl.root = launched
            .get("data_root")
            .and_then(Value::as_str)
            .map(PathBuf::from);
        ctl
    }

    fn try_run(&self, args: &[&str]) -> Result<Value, (i32, Value)> {
        let out = Command::new(&self.exe)
            .args(["--fixture", "empty", "--instance", &self.instance])
            .args(args)
            .output()
            .map_err(|e| (-1, json!({ "spawn": e.to_string() })))?;
        let value: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(
            |_| json!({ "unparsed": String::from_utf8_lossy(&out.stdout).into_owned() }),
        );
        if out.status.success() {
            Ok(value)
        } else {
            Err((out.status.code().unwrap_or(-1), value))
        }
    }

    #[expect(
        clippy::panic,
        reason = "a test helper: a subcommand that fails fails the test, with its output"
    )]
    fn run(&self, args: &[&str]) -> Value {
        self.try_run(args)
            .unwrap_or_else(|(code, value)| panic!("kyubi-ctl {args:?} exited {code}: {value}"))
    }

    fn act(&self, action: &str) {
        self.run(&["do", action]);
    }

    /// The elements of the OS tree a selector matches.
    fn find(&self, selector: &str) -> Vec<Value> {
        self.run(&["a11y", "find", selector])
            .get("elements")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    /// Polls `find` until `selector` matches `n` elements.
    fn find_n(&self, selector: &str, n: usize) -> Vec<Value> {
        let started = Instant::now();
        loop {
            let found = self.find(selector);
            if found.len() == n {
                return found;
            }
            assert!(
                started.elapsed() < Duration::from_secs(15),
                "{selector} matched {} elements, not {n}: {found:?}",
                found.len()
            );
            pause(Duration::from_millis(250));
        }
    }
}

impl Drop for Ctl {
    fn drop(&mut self) {
        let _shutdown = self.try_run(&["shutdown"]);
        if let Some(root) = self.root.take() {
            pause(Duration::from_secs(1));
            let _removed = std::fs::remove_dir_all(root);
        }
    }
}

/// Roles a reader does not announce by name, so they need no label: the
/// containers GPUI writes for layout, the window (labelled by its title),
/// and the text runs an input writes beneath its own labelled node.
const UNNAMED_ROLES: [&str; 5] = [
    "GenericContainer",
    "Window",
    "TextRun",
    "Unknown",
    "ScrollView",
];

/// The nodes of a `kyubi-ctl a11y dump`, by their ephemeral keys.
pub(super) fn nodes(dump: &Value) -> Option<&serde_json::Map<String, Value>> {
    dump.pointer("/tree/nodes").and_then(Value::as_object)
}

/// A node's role, as GPUI's dump writes AccessKit's (`"ListBoxOption"`).
pub(super) fn role(node: &Value) -> &str {
    node.pointer("/aria/role")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// A node's label, empty when it has none.
pub(super) fn label(node: &Value) -> &str {
    node.pointer("/aria/label")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// The name of the GPUI element a node was drawn from, such as
/// `setting-3-0`: the dump writes the element ID's `Debug` form
/// (`Name("setting-3-0")`) in debug builds, which the automation build is.
pub(super) fn element_name(node: &Value) -> Option<&str> {
    let id = node.get("element_id").and_then(Value::as_str)?;
    let start = id.find('"')?;
    let end = id.rfind('"')?;
    id.get(start + 1..end).filter(|_| end > start)
}

/// Where a node came from, for a message.
fn whence(node: &Value) -> String {
    format!(
        "{} at {} ({})",
        role(node),
        node.get("element_id")
            .and_then(Value::as_str)
            .unwrap_or("no element ID"),
        node.get("source_location")
            .and_then(Value::as_str)
            .unwrap_or("no source location"),
    )
}

/// The contract's violations in one dump of GPUI's tree, read
/// unredacted: nodes with an announced role and no label. Synthetic nodes
/// are the inputs' own text runs.
pub(super) fn contract(dump: &Value) -> Vec<String> {
    let Some(nodes) = nodes(dump) else {
        return vec!["the dump has no nodes".to_owned()];
    };
    nodes
        .values()
        .filter(|node| node.get("synthetic").and_then(Value::as_bool) != Some(true))
        .filter(|node| node.pointer("/aria/role").is_some())
        .filter_map(|node| {
            let announced = !UNNAMED_ROLES.contains(&role(node));
            (announced && label(node).is_empty()).then(|| format!("no label: {}", whence(node)))
        })
        .collect()
}

/// On Windows, the problems with the `accessibility_id`s of the OS tree's
/// elements (`kyubi-ctl a11y find '*'`): outside the scheme, or used twice.
pub(super) fn id_problems(elements: &[Value]) -> Vec<String> {
    let mut problems = Vec::new();
    for (id, n) in ids(elements) {
        if !well_formed(&id) {
            problems.push(format!("{id} is not from the scheme"));
        }
        if n > 1 {
            problems.push(format!("{id} is used {n} times"));
        }
    }
    problems
}

/// The `AutomationId`s Windows gives the window frame it draws around
/// kyubi's content (read 2026-12-03); they are not kyubi's.
const FRAME_IDS: [&str; 5] = [
    "TitleBar",
    "SystemMenuBar",
    "Minimize-Restore",
    "Maximize-Restore",
    "Close",
];

/// Every `accessibility_id` of kyubi's the OS tree reports, with its count.
fn ids(elements: &[Value]) -> BTreeMap<String, usize> {
    let mut seen = BTreeMap::new();
    for e in elements {
        if let Some(id) = e
            .get("accessibility_id")
            .and_then(Value::as_str)
            .filter(|id| !FRAME_IDS.contains(id))
        {
            *seen.entry(id.to_owned()).or_insert(0) += 1;
        }
    }
    seen
}

/// Whether an ID is from kyubi's scheme and holds nothing that looks like
/// a Matrix identifier (`@user:server`, `!room:server`, `#alias`, `$event`)
/// or an `acct-id`.
fn well_formed(id: &str) -> bool {
    id.strip_prefix("kyubi.").is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-'))
            && !rest.contains("acct")
    })
}

/// The `PanelId` of the first panel of `view` in the snapshot.
fn panel_of(ctl: &Ctl, view: &str) -> u64 {
    fn find(v: &Value, view: &str) -> Option<u64> {
        match v {
            Value::Object(map) if map.get("view").and_then(Value::as_str) == Some(view) => {
                map.get("id").and_then(Value::as_u64)
            }
            Value::Object(map) => map.values().find_map(|v| find(v, view)),
            Value::Array(items) => items.iter().find_map(|v| find(v, view)),
            _ => None,
        }
    }
    find(&ctl.run(&["snapshot"]), view).expect("the snapshot holds a panel of the view")
}

/// The hints of which-key's overlay in a dump: the labels of the items of
/// the `Status` node labelled "Pending keys", once it is drawn.
fn which_key_hints(dump: &Value) -> Option<Vec<String>> {
    let nodes = nodes(dump)?;
    let overlay = nodes
        .values()
        .find(|n| role(n) == "Status" && label(n) == "Pending keys")?;
    let hints: Vec<String> = overlay
        .get("children")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(|key| nodes.get(key.as_str()?))
        .map(|n| label(n).to_owned())
        .collect();
    (!hints.is_empty()).then_some(hints)
}

/// While `space` is pending, which-key's overlay is a `Status` whose items
/// each name a key and what it does ("o: …"). Polled past the overlay's
/// show delay; `escape` ends the sequence afterwards.
fn which_key_in_the_tree(ctl: &Ctl) -> Vec<String> {
    let mut problems = Vec::new();
    ctl.run(&["keys", "space"]);
    let started = Instant::now();
    let hints = loop {
        let dump = ctl.run(&["a11y", "dump", "--unredacted"]);
        if let Some(hints) = which_key_hints(&dump) {
            break hints;
        }
        if started.elapsed() > Duration::from_secs(10) {
            problems.push("which-key: no \"Pending keys\" status with hints after `space`".into());
            break Vec::new();
        }
        pause(Duration::from_millis(250));
    };
    for hint in &hints {
        let named = hint
            .split_once(": ")
            .is_some_and(|(key, what)| !key.trim().is_empty() && !what.trim().is_empty());
        if !named {
            problems.push(format!(
                "which-key: the hint {hint:?} is not \"key: action\""
            ));
        }
    }
    ctl.run(&["keys", "escape"]);
    problems
}

/// After `settings_editor::SelectNext`, the dump's `active_descendant_focus`
/// is the node of the setting the snapshot reports selected: the panel
/// keeps focus while `j` and `k` move the selection.
fn active_descendant_is_the_selected_setting(ctl: &Ctl) -> (Vec<String>, String) {
    ctl.act("workspace::OpenSettings");
    ctl.act("settings_editor::SelectNext");
    let p = panel_of(ctl, "settings");
    let snapshot = ctl.run(&["snapshot"]);
    let rows = find_settings_rows(&snapshot);
    let Some(at) = rows
        .iter()
        .position(|r| r.get("selected").and_then(Value::as_bool) == Some(true))
    else {
        let problem = "settings: the snapshot has no selected setting".to_owned();
        return (vec![problem], String::new());
    };
    let wanted = format!("setting-{p}-{at}");
    let dump = ctl.run(&["a11y", "dump", "--unredacted"]);
    let focus = dump
        .pointer("/tree/active_descendant_focus")
        .and_then(Value::as_str);
    let report = format!(
        "active_descendant_focus is {focus:?}, gpui_focus {:?}; wanted {wanted}",
        dump.pointer("/tree/gpui_focus")
    );
    let Some(node) = focus.and_then(|key| nodes(&dump)?.get(key)) else {
        let problem = format!("settings: no active descendant after SelectNext; wanted {wanted}");
        return (vec![problem], report);
    };
    let mut problems = Vec::new();
    if element_name(node) != Some(wanted.as_str()) {
        problems.push(format!(
            "settings: the active descendant is {}, not {wanted}",
            whence(node)
        ));
    }
    if node.pointer("/aria/selected").and_then(Value::as_bool) != Some(true) {
        problems.push(format!(
            "settings: the active descendant {} is not selected",
            whence(node)
        ));
    }
    (problems, report)
}

/// The settings editor's rows in a snapshot.
fn find_settings_rows(snapshot: &Value) -> Vec<Value> {
    fn find(v: &Value) -> Option<&Vec<Value>> {
        match v {
            Value::Object(map) if map.get("kind").and_then(Value::as_str) == Some("settings") => {
                map.get("rows").and_then(Value::as_array)
            }
            Value::Object(map) => map.values().find_map(find),
            Value::Array(items) => items.iter().find_map(find),
            _ => None,
        }
    }
    find(snapshot).cloned().unwrap_or_default()
}

#[test]
#[ignore = "needs a desktop and the automation build; run it through `just e2e --tier a11y`"]
fn every_view_meets_the_accessibility_contract() {
    let ctl = Ctl::launch("a11y-contract");
    // The palette and every view the workspace opens without an account;
    // the timeline, the composer and the navigator's entries need accounts
    // and are checked in the GUI tier.
    let check = |what: &str| -> Vec<String> {
        let dump = ctl.run(&["a11y", "dump", "--unredacted"]);
        let mut found = contract(&dump);
        if cfg!(windows) {
            found.extend(id_problems(&ctl.find("*")));
        }
        found.into_iter().map(|p| format!("{what}: {p}")).collect()
    };
    let mut problems = check("start");
    for action in [
        "workspace::OpenNavigator",
        "workspace::OpenAccountManager",
        "workspace::OpenSettings",
        "workspace::OpenLog",
    ] {
        ctl.act(action);
        problems.extend(check(action));
    }
    // Before the split and the collapse, while the settings panel is
    // drawn in full.
    let (found, report) = active_descendant_is_the_selected_setting(&ctl);
    println!("a11y-contract: {report}");
    problems.extend(found);
    problems.extend(which_key_in_the_tree(&ctl));
    for action in [
        "tab_group::SplitRight",
        "tab_group::Collapse",
        "palette::Open",
    ] {
        ctl.act(action);
        problems.extend(check(action));
    }
    assert!(
        problems.is_empty(),
        "the accessibility contract is broken:\n{}",
        problems.join("\n")
    );
}

#[test]
#[ignore = "needs a desktop and the automation build; run it through `just e2e --tier a11y`"]
fn a_fresh_window_exposes_its_tree_and_takes_press_and_set_value() {
    let ctl = Ctl::launch("a11y-smoke");
    let start = panel_of(&ctl, "start");
    let navigator = panel_of(&ctl, "navigator");

    // GPUI's own tree fills once a client has asked (Q87).
    let dump = ctl.run(&["a11y", "dump"]);
    let nodes = dump.get("nodes").and_then(Value::as_u64).unwrap_or(0);
    println!("a11y-smoke: GPUI's tree holds {nodes} nodes");
    assert!(nodes > 1, "GPUI built no tree beyond its root: {dump}");

    if cfg!(windows) {
        // The structural IDs, found by AutomationId in a window that was
        // never in front.
        for id in [
            "kyubi.region.centre".to_owned(),
            "kyubi.status".to_owned(),
            format!("kyubi.panel.start.{start}"),
            format!("kyubi.panel.navigator.{navigator}"),
            "kyubi.dock.left".to_owned(),
        ] {
            ctl.find_n(&id, 1);
            println!("a11y-smoke: found {id}");
        }
    } else {
        // xa11y reads no AT-SPI AccessibleId, so Linux selects by role and
        // name.
        ctl.find_n(r#"[name="Centre"]"#, 1);
    }

    // ValuePattern.SetValue on gpui-base's input: the query filters the
    // palette down to the four split actions, the first of them selected.
    ctl.act("palette::Open");
    let query = if cfg!(windows) {
        "kyubi.palette.query".to_owned()
    } else {
        r#"[name="Filter actions"]"#.to_owned()
    };
    if cfg!(windows) {
        ctl.run(&["a11y", "set-value", &query, "tab_group::split"]);
    } else {
        // accesskit_atspi_common 0.19.1 offers no AT-SPI EditableText,
        // which xa11y's set-value writes through, so on Linux the value goes
        // in through the keymap instead (Q89, 2026-12-03).
        ctl.run(&["type", "tab_group::split"]);
    }
    let entry = if cfg!(windows) {
        "kyubi.palette.item.tab_group::SplitRight".to_owned()
    } else {
        r#"[name="tab_group::SplitRight"]"#.to_owned()
    };
    ctl.find_n(&entry, 1);
    println!("a11y-smoke: set-value filtered the palette");

    // Pressing an entry reaches its Click handler: the palette closes and
    // the action splits the focused group. An option has a selected state,
    // so AccessKit gives it UIA SelectionItem rather than Invoke, and
    // Select on the entry already selected does nothing (Q88); SplitRight
    // sorts last of the four, so it is not the selected one.
    let before = ctl.run(&["snapshot"]);
    ctl.run(&["a11y", "press", &entry]);
    let started = Instant::now();
    loop {
        let after = ctl.run(&["snapshot"]);
        let groups = |s: &Value| s.to_string().matches("\"tab_group\"").count();
        if groups(&after) == groups(&before) + 1 {
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "press did not run the entry's action: {after}"
        );
        pause(Duration::from_millis(250));
    }
    println!("a11y-smoke: press ran the palette entry's action");
}
