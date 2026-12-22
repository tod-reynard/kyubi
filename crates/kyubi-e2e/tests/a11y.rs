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
//!   descendant. Every divider of a drawn split must be a labelled
//!   `Splitter` with the weight before it as its value, and once the
//!   centre is split, `kyubi-ctl a11y increment` and `decrement` on its
//!   divider must move the weights, or on Windows be refused by UI
//!   Automation and leave them (Q314). The GUI tier runs the same
//!   [`contract`] over the views that need accounts: the timelines and the
//!   navigator, and, each while it is open, the thread panel, the thread
//!   list, the space browser and its leave question, the members view, a
//!   timeline's pinned-events list, an event panel and the verification
//!   panel's masked recovery-key field, with text typed into it.
//! - **The smoke test** (Q88 on Windows, Q89 on Linux) checks that a fresh
//!   window, never brought to the front, exposes a populated tree with the
//!   expected IDs (role and name pairs on Linux), that pressing a palette
//!   entry (UIA `SelectionItem.Select`) reaches its Click handler and runs
//!   its action, and that
//!   `ValuePattern.SetValue` reaches gpui-base's input (the palette query
//!   filters).
//!
//! - **The Invoke test** (Q88's open half) presses the start panel's
//!   accounts button, which has only an `on_click`, through UIA Invoke
//!   (AT-SPI `click`) in the minimized window, and waits for the account
//!   manager it opens.
//!
//! All three are `#[ignore]`d; `just e2e` runs them in its `a11y` tier with the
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

/// The name a reader announces a node by, as AccessKit's adapters give it
/// (`accesskit_windows` 0.34 and `accesskit_atspi_common` 0.19.1,
/// `name()`, through `accesskit_consumer` 0.38's
/// `label_comes_from_value`): a `Label` is named by its value, the text
/// GPUI's text elements with an ID write there (`InteractiveText`, which
/// draws a message's rich text), and any other node by its label. Empty
/// when it has none.
pub(super) fn name(node: &Value) -> &str {
    if role(node) == "Label" {
        node.pointer("/aria/value")
            .and_then(Value::as_str)
            .unwrap_or_default()
    } else {
        label(node)
    }
}

/// The name of the GPUI element a node was drawn from, such as
/// `setting-3-log.filter`: the dump writes the element ID's `Debug` form
/// (`Name("setting-3-log.filter")`) in debug builds, which the automation build is.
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
/// unredacted. Synthetic nodes are the inputs' own text runs.
///
/// - Every node with a role a reader announces has a [`name`]: a label,
///   or for a `Label` its value.
/// - Every node with a selected state has a Click action: AccessKit sends
///   UIA `SelectionItem.Select` and AT-SPI's `click` as Click, and the
///   element's handler dispatches the named action its keys reach (D25).
/// - A keyboard shortcut is a binding, never an action's name, which is
///   what `Window::keystroke_text_for` answers for an unbound action.
pub(super) fn contract(dump: &Value) -> Vec<String> {
    let Some(nodes) = nodes(dump) else {
        return vec!["the dump has no nodes".to_owned()];
    };
    let mut problems = Vec::new();
    for node in nodes
        .values()
        .filter(|node| node.get("synthetic").and_then(Value::as_bool) != Some(true))
        .filter(|node| node.pointer("/aria/role").is_some())
    {
        if !UNNAMED_ROLES.contains(&role(node)) && name(node).is_empty() {
            problems.push(format!("no label: {}", whence(node)));
        }
        if node.pointer("/aria/selected").is_some() && !actions(node).contains(&"Click") {
            problems.push(format!("a selected state and no Click: {}", whence(node)));
        }
        if let Some(keys) = shortcut(node)
            && (keys.trim().is_empty() || keys.contains("::"))
        {
            problems.push(format!(
                "the shortcut {keys:?} is no binding: {}",
                whence(node)
            ));
        }
        if SECRET_FIELDS.contains(&label(node)) && node.pointer("/aria/value").is_some() {
            problems.push(format!(
                "a secret field publishes a value: {}",
                whence(node)
            ));
        }
    }
    // Nor do they write text runs beneath them.
    for node in nodes.values().filter(|n| SECRET_FIELDS.contains(&label(n))) {
        let runs = node
            .get("children")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|key| nodes.get(key.as_str()?))
            .any(|child| role(child) == "TextRun");
        if runs {
            problems.push(format!("a secret field writes text runs: {}", whence(node)));
        }
    }
    problems
}

/// The labels of the masked fields, which publish no value
/// (ui-and-keyboard.md, Accessibility, "Masked inputs publish no value").
const SECRET_FIELDS: [&str; 2] = ["Recovery key", "Password"];

/// The accessibility actions a node takes (`"Click"`, `"Focus"`, ...).
pub(super) fn actions(node: &Value) -> Vec<&str> {
    node.pointer("/aria/on_action")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_str).collect())
}

/// A node's description, its `aria_description`.
pub(super) fn description(node: &Value) -> &str {
    node.pointer("/aria/description")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// A node's keyboard shortcut, its `aria_keyshortcuts`.
pub(super) fn shortcut(node: &Value) -> Option<&str> {
    node.pointer("/aria/keyboard_shortcut")
        .and_then(Value::as_str)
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

/// While `g` is pending in the focused tab group (`g t`, the next tab, in
/// every preset since D119 took `space` out of `kyubi`), which-key's overlay
/// is a `Status` whose items each name a key and what it does ("t: …").
/// Polled past the overlay's show delay; `escape` ends the sequence afterwards.
fn which_key_in_the_tree(ctl: &Ctl) -> Vec<String> {
    let mut problems = Vec::new();
    ctl.run(&["keys", "g"]);
    let started = Instant::now();
    let hints = loop {
        let dump = ctl.run(&["a11y", "dump", "--unredacted"]);
        if let Some(hints) = which_key_hints(&dump) {
            break hints;
        }
        if started.elapsed() > Duration::from_secs(10) {
            problems.push("which-key: no \"Pending keys\" status with hints after `g`".into());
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
    let Some(key) = rows
        .iter()
        .find(|r| r.get("selected").and_then(Value::as_bool) == Some(true))
        .and_then(|r| r.get("key").and_then(Value::as_str))
    else {
        let problem = "settings: the snapshot has no selected setting".to_owned();
        return (vec![problem], String::new());
    };
    let wanted = format!("setting-{p}-{key}");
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

/// Each palette entry carries a shortcut exactly when `kyubi-ctl actions`,
/// asked before the palette opened, reports a binding for its action
/// where the palette dispatches it. Fails when no entry shown is bound, so
/// it cannot pass over shortcuts that are all missing.
fn palette_shortcuts_are_the_bindings(ctl: &Ctl) -> Vec<String> {
    let listed = ctl.run(&["actions"]);
    let bound: BTreeMap<String, bool> = listed["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| Some((a["name"].as_str()?.to_owned(), a["binding"].is_string())))
        .collect();
    ctl.act("palette::Open");
    // An action's name finds its entry; these are bound.
    ctl.run(&["type", "tab_group::split"]);
    let dump = ctl.run(&["a11y", "dump", "--unredacted"]);
    ctl.act("palette::Close");
    let Some(nodes) = nodes(&dump) else {
        return vec!["palette: the dump has no nodes".to_owned()];
    };
    let mut problems = Vec::new();
    let mut with_keys = 0;
    for node in nodes
        .values()
        .filter(|n| element_name(n).is_some_and(|e| e.starts_with("palette-entry-")))
    {
        // An entry is labelled with what it does and described with its
        // action's name.
        let name = description(node);
        let wanted = bound.get(name).copied().unwrap_or(false);
        let has = shortcut(node).is_some();
        with_keys += usize::from(has);
        if wanted != has {
            problems.push(format!(
                "palette: {name} has shortcut {:?}, and `actions` says bound: {wanted}",
                shortcut(node)
            ));
        }
    }
    if with_keys == 0 {
        problems.push("palette: no entry shown carries a shortcut".to_owned());
    }
    problems
}

/// On Windows, UIA Select on a setting that is not selected (its row's
/// `kyubi.panel.settings.<p>.setting.<key>`) selects it, through the row's
/// Click handler and `settings_editor::Select`.
fn pressing_a_setting_selects_it(ctl: &Ctl) -> Vec<String> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let p = panel_of(ctl, "settings");
    let rows = find_settings_rows(&ctl.run(&["snapshot"]));
    let Some(key) = rows
        .iter()
        .find(|r| r.get("selected").and_then(Value::as_bool) == Some(false))
        .and_then(|r| r.get("key").and_then(Value::as_str))
        .map(str::to_owned)
    else {
        return vec!["settings: no unselected setting to press".to_owned()];
    };
    ctl.run(&[
        "a11y",
        "press",
        &format!("kyubi.panel.settings.{p}.setting.{key}"),
    ]);
    let started = Instant::now();
    loop {
        let rows = find_settings_rows(&ctl.run(&["snapshot"]));
        let selected = rows
            .iter()
            .any(|r| r.get("key") == Some(&json!(key)) && r.get("selected") == Some(&json!(true)));
        if selected {
            return Vec::new();
        }
        if started.elapsed() > Duration::from_secs(10) {
            return vec![format!("settings: pressing {key} did not select it")];
        }
        pause(Duration::from_millis(250));
    }
}

/// A split in a snapshot: its region, ID, axis and weights.
struct SplitSeen {
    region: String,
    id: String,
    axis: String,
    weights: Vec<u64>,
}

/// The splits of the regions a snapshot reports drawn (the centre, and the
/// docks shown), outermost first.
fn drawn_splits(snapshot: &Value) -> Vec<SplitSeen> {
    fn walk(v: &Value, region: &str, out: &mut Vec<SplitSeen>) {
        if v.get("kind").and_then(Value::as_str) == Some("split") {
            let id = v.get("id").and_then(Value::as_str).unwrap_or_default();
            let axis = v.get("axis").and_then(Value::as_str).unwrap_or_default();
            let weights = v
                .get("weights")
                .and_then(Value::as_array)
                .map_or_else(Vec::new, |w| w.iter().filter_map(Value::as_u64).collect());
            out.push(SplitSeen {
                region: region.to_owned(),
                id: id.to_owned(),
                axis: axis.to_owned(),
                weights,
            });
        }
        for child in v
            .get("children")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            walk(child, region, out);
        }
    }
    fn regions(v: &Value) -> Option<&Vec<Value>> {
        match v {
            Value::Object(map) => map
                .get("regions")
                .and_then(Value::as_array)
                .or_else(|| map.values().find_map(regions)),
            _ => None,
        }
    }
    let mut out = Vec::new();
    for region in regions(snapshot).into_iter().flatten() {
        if region.get("visibility").and_then(Value::as_str) == Some("shown")
            && let Some(tree) = region.get("tree")
        {
            let name = region
                .get("region")
                .and_then(Value::as_str)
                .unwrap_or_default();
            walk(tree, name, &mut out);
        }
    }
    out
}

/// Every divider of a drawn split is a labelled `Splitter` in GPUI's tree,
/// drawn as `divider-<i>.<g>-<c>`, whose value is the weight of the child
/// before it as a percentage and which takes Increment, Decrement and
/// `SetValue` (ui-and-keyboard.md, Accessibility). Returns the problems and
/// how many dividers it checked.
fn dividers(dump: &Value, snapshot: &Value) -> (Vec<String>, usize) {
    let Some(nodes) = nodes(dump) else {
        return (vec!["dividers: the dump has no nodes".to_owned()], 0);
    };
    let mut problems = Vec::new();
    let mut checked = 0;
    for SplitSeen { id, weights, .. } in drawn_splits(snapshot) {
        for (c, weight) in weights
            .iter()
            .enumerate()
            .take(weights.len().saturating_sub(1))
        {
            checked += 1;
            let name = format!("divider-{id}-{c}");
            let Some(node) = nodes
                .values()
                .find(|n| element_name(n) == Some(name.as_str()))
            else {
                problems.push(format!("dividers: no node drawn as {name}"));
                continue;
            };
            if role(node) != "Splitter" || label(node).is_empty() {
                problems.push(format!(
                    "dividers: not a labelled Splitter: {}",
                    whence(node)
                ));
            }
            let percent = u32::try_from(*weight).map_or(f64::NAN, f64::from) / 100.;
            let value = node.pointer("/aria/numeric_value").and_then(Value::as_f64);
            if value.is_none_or(|v| (v - percent).abs() > 1e-9) {
                problems.push(format!(
                    "dividers: value {value:?}, not the weight {percent}: {}",
                    whence(node)
                ));
            }
            let takes = actions(node);
            for action in ["Increment", "Decrement", "SetValue"] {
                if !takes.contains(&action) {
                    problems.push(format!("dividers: no {action}: {}", whence(node)));
                }
            }
        }
    }
    (problems, checked)
}

/// The OS tree's selector of the first divider of `split`: its
/// `accessibility_id` on Windows, its name elsewhere (xa11y reads no
/// AT-SPI `AccessibleId`), which names columns for a side-by-side split
/// and rows for a stacked one.
fn divider_selector(split: &SplitSeen) -> String {
    if cfg!(windows) {
        format!("kyubi.split.{}.divider.0", split.id)
    } else {
        let between = if split.axis == "vertical" {
            "rows"
        } else {
            "columns"
        };
        format!(r#"[name="Divider between {between} 1 and 2"]"#)
    }
}

/// `UIA_E_INVALIDOPERATION` (0x80131509) as the signed HRESULT xa11y-windows
/// 0.16.2 puts in its platform error: what UI Automation answers to
/// `RangeValue.SetValue` on a split divider, whose `RangeValue` AccessKit
/// reports read-only (Q314).
const UIA_INVALID_OPERATION: &str = "(-2146233079)";

/// `kyubi-ctl a11y increment` and `decrement` on the centre's first divider
/// move a weight through it, by one step (5 %) each way, through the
/// divider's handlers and `tab_group::ResizeSplit`; the snapshot's weights
/// show it. Needs a side-by-side split in the centre.
///
/// On Windows each is refused instead, and the weights stay: until
/// AccessKit lists `Splitter` among the roles that can be written
/// (AccessKit issue 866; Q314), it reports the divider's `RangeValue`
/// read-only, and UI Automation refuses `SetValue` with
/// `UIA_E_INVALIDOPERATION` before the divider's handler runs. A step that
/// succeeds there fails this check, so an upstream fix turns it red: then
/// drop the Windows branch and settle Q314.
#[expect(
    clippy::print_stdout,
    reason = "a test helper: the tier's log reports what the OS tree offered"
)]
fn a_divider_moves_a_weight(ctl: &Ctl) -> Vec<String> {
    let weights_of = |id: &str| {
        drawn_splits(&ctl.run(&["snapshot"]))
            .into_iter()
            .find(|s| s.id == id)
            .map_or_else(Vec::new, |s| s.weights)
    };
    let Some(split) = drawn_splits(&ctl.run(&["snapshot"]))
        .into_iter()
        .find(|s| s.region == "centre")
    else {
        return vec!["dividers: the centre has no split to resize".to_owned()];
    };
    let (id, before) = (split.id.clone(), split.weights.clone());
    let selector = divider_selector(&split);
    let found = ctl.find_n(&selector, 1);
    println!("a11y-contract: the divider in the OS tree: {found:?}");
    let mut problems = Vec::new();
    if cfg!(windows) {
        for op in ["increment", "decrement"] {
            match ctl.try_run(&["a11y", op, &selector]) {
                Err((_, out))
                    if out.pointer("/error/kind").and_then(Value::as_str) == Some("Failed")
                        && out
                            .pointer("/error/message")
                            .and_then(Value::as_str)
                            .is_some_and(|m| m.contains(UIA_INVALID_OPERATION)) =>
                {
                    println!(
                        "a11y-contract: {op} on {selector} refused by UIA as Q314 expects: {out}"
                    );
                }
                Err((code, out)) => problems.push(format!(
                    "dividers: {op} on {selector} failed otherwise than Q314's refusal: exited {code}: {out}"
                )),
                Ok(out) => problems.push(format!(
                    "dividers: UIA took {op} on {selector}, which Q314 expects it to refuse; \
                     if AccessKit issue 866 is fixed, drop the Windows branch and settle Q314: {out}"
                )),
            }
        }
        let now = weights_of(&id);
        if now != before {
            problems.push(format!(
                "dividers: a refused step moved the weights from {before:?} to {now:?}"
            ));
        }
        return problems;
    }
    for (op, step) in [("increment", 500_i64), ("decrement", 0)] {
        ctl.run(&["a11y", op, &selector]);
        let wanted = before
            .first()
            .map(|w| i64::try_from(*w).unwrap_or(0) + step);
        let started = Instant::now();
        loop {
            let now = weights_of(&id);
            let first = now.first().and_then(|w| i64::try_from(*w).ok());
            if first == wanted {
                println!("a11y-contract: {op} on {selector} made the weights {now:?}");
                break;
            }
            if started.elapsed() > Duration::from_secs(10) {
                problems.push(format!(
                    "dividers: {op} on {selector} left the weights {now:?}, wanted the first {wanted:?} (before {before:?})"
                ));
                break;
            }
            pause(Duration::from_millis(250));
        }
    }
    problems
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
        let (divider_problems, checked) = dividers(&dump, &ctl.run(&["snapshot"]));
        println!("a11y-contract: {what}: {checked} dividers checked");
        found.extend(divider_problems);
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
    problems.extend(the_password_field_is_masked(&ctl));
    // The log gives the bottom dock 16 lines (D155), which in a runner's
    // small window leaves few settings drawn, and the next checks press them.
    ctl.run(&["do", "workspace::ToggleDock", r#"{"side":"bottom"}"#]);
    // Before the split and the collapse, while the settings panel is
    // drawn in full.
    let (found, report) = active_descendant_is_the_selected_setting(&ctl);
    println!("a11y-contract: {report}");
    problems.extend(found);
    problems.extend(pressing_a_setting_selects_it(&ctl));
    problems.extend(which_key_in_the_tree(&ctl));
    ctl.act("tab_group::SplitRight");
    problems.extend(check("tab_group::SplitRight"));
    problems.extend(a_divider_moves_a_weight(&ctl));
    // While the focused panel is drawn: a collapsed group's is not, and
    // no binding is found from an element the last frame did not draw.
    problems.extend(palette_shortcuts_are_the_bindings(&ctl));
    for action in ["tab_group::Collapse", "palette::Open"] {
        ctl.act(action);
        problems.extend(check(action));
    }
    assert!(
        problems.is_empty(),
        "the accessibility contract is broken:\n{}",
        problems.join("\n")
    );
}

/// The password field of the account manager's form with text typed into it:
/// the tree has the field and neither a value nor text runs ([`contract`]'s
/// secret-field rule). The text is a placeholder and is never submitted.
fn the_password_field_is_masked(ctl: &Ctl) -> Vec<String> {
    ctl.act("account_manager::Add");
    ctl.act("add_account::NextField");
    ctl.run(&["type", "not a password"]);
    let dump = ctl.run(&["a11y", "dump", "--unredacted"]);
    let mut problems = contract(&dump);
    let fields = nodes(&dump).map_or(0, |nodes| {
        nodes.values().filter(|n| label(n) == "Password").count()
    });
    if fields != 1 {
        problems.push(format!("{fields} password fields in the tree, wanted one"));
    }
    ctl.act("add_account::Cancel");
    problems
        .into_iter()
        .map(|p| format!("password field: {p}"))
        .collect()
}

#[test]
#[ignore = "needs a desktop and the automation build; run it through `just e2e --tier a11y`"]
fn a_fresh_window_exposes_its_tree_and_takes_press_and_set_value() {
    let ctl = Ctl::launch("a11y-smoke");
    let start = panel_of(&ctl, "start");
    let navigator = panel_of(&ctl, "navigator");
    let managers = |ctl: &Ctl| {
        ctl.run(&["snapshot"])
            .to_string()
            .matches("\"view\":\"account_manager\"")
            .count()
    };
    assert_eq!(
        managers(&ctl),
        0,
        "the empty fixture opens no account manager"
    );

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
    // palette down to the split actions offered here, the first selected.
    // The navigator, focused at first, does not split (D94).
    ctl.act("workspace::OpenSettings");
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
        r#"[name="Split right"]"#.to_owned()
    };
    ctl.find_n(&entry, 1);
    println!("a11y-smoke: set-value filtered the palette");

    // Pressing an entry reaches its Click handler: the palette closes and
    // the action splits the focused group. An option has a selected state,
    // so AccessKit gives it UIA SelectionItem rather than Invoke, and
    // Select on the entry already selected does nothing (Q88); "Split
    // below" is listed before "Split right", so this is not the selected
    // one.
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

/// Q88's open half: UIA Invoke (AT-SPI `click`) on a control that is
/// invocable in AccessKit's sense, with no selected, toggled or expanded
/// state, and that has no accessibility Click handler of its own, takes
/// GPUI's fallback, a mouse click synthesized at the node's centre, and
/// reaches its `on_click` in a window that is minimized. The control is the
/// start panel's accounts button, which opens the account manager. Its
/// node in GPUI's tree and its `find` output (actions, states, bounds) are
/// printed before the press, so a failure still shows what was offered.
#[test]
#[ignore = "needs a desktop and the automation build; run it through `just e2e --tier a11y`"]
fn invoke_reaches_an_on_click_in_a_minimized_window() {
    let ctl = Ctl::launch("a11y-invoke");
    let start = panel_of(&ctl, "start");
    let managers = |ctl: &Ctl| {
        ctl.run(&["snapshot"])
            .to_string()
            .matches("\"view\":\"account_manager\"")
            .count()
    };
    assert_eq!(
        managers(&ctl),
        0,
        "the empty fixture opens no account manager"
    );

    // Invocable in AccessKit's sense: Click, and no selected, toggled or
    // expanded state (`accesskit_consumer` 0.38 `Node::is_invocable`).
    let dump = ctl.run(&["a11y", "dump", "--unredacted"]);
    let wanted = format!("kyubi.panel.start.{start}.accounts");
    let node = nodes(&dump)
        .and_then(|nodes| {
            nodes
                .values()
                .find(|n| element_name(n) == Some(wanted.as_str()))
        })
        .cloned()
        .unwrap_or_else(|| panic!("no node drawn as {wanted}: {dump}"));
    println!("a11y-invoke: the button in GPUI's tree: {node}");
    assert_eq!(role(&node), "Button", "{node}");
    assert!(actions(&node).contains(&"Click"), "no Click: {node}");
    for state in ["selected", "toggled", "expanded"] {
        assert!(
            node.pointer(&format!("/aria/{state}")).is_none(),
            "a {state} state makes it not invocable: {node}"
        );
    }

    let button = if cfg!(windows) {
        format!("kyubi.panel.start.{start}.accounts")
    } else {
        r#"[name="Open accounts"]"#.to_owned()
    };
    let found = ctl.find_n(&button, 1);
    println!("a11y-invoke: the button in the OS tree: {found:?}");
    ctl.run(&["a11y", "press", &button]);
    let started = Instant::now();
    while managers(&ctl) == 0 {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "pressing the accounts button opened no account manager: {found:?}"
        );
        pause(Duration::from_millis(250));
    }
    println!("a11y-invoke: press on the accounts button reached its on_click");
}
