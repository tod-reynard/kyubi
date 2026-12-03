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
//!   holds no identifier and is unique in the window.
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

/// The contract's violations in one dump: nodes with an announced role and
/// no label. Synthetic nodes are the inputs' own text runs.
fn unlabelled(dump: &Value) -> Vec<String> {
    let Some(nodes) = dump.pointer("/tree/nodes").and_then(Value::as_object) else {
        return vec!["the dump has no nodes".to_owned()];
    };
    nodes
        .values()
        .filter(|node| node.get("synthetic").and_then(Value::as_bool) != Some(true))
        .filter_map(|node| {
            let role = node.pointer("/aria/role").and_then(Value::as_str)?;
            let label = node.pointer("/aria/label").and_then(Value::as_str);
            let announced = !UNNAMED_ROLES.contains(&role);
            (announced && label.is_none_or(str::is_empty)).then(|| {
                format!(
                    "{role} at {} ({})",
                    node.get("element_id")
                        .and_then(Value::as_str)
                        .unwrap_or("no element ID"),
                    node.get("source_location")
                        .and_then(Value::as_str)
                        .unwrap_or("no source location"),
                )
            })
        })
        .collect()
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

#[test]
#[ignore = "needs a desktop and the automation build; run it through `just e2e --tier a11y`"]
fn every_view_meets_the_accessibility_contract() {
    let ctl = Ctl::launch("a11y-contract");
    // The palette and every view the workspace opens without an account;
    // the timeline, the composer and the navigator's entries need accounts
    // and are checked in the GUI tier.
    let mut problems = Vec::new();
    let mut check = |what: &str| {
        let dump = ctl.run(&["a11y", "dump", "--unredacted"]);
        for p in unlabelled(&dump) {
            problems.push(format!("{what}: {p}"));
        }
        if cfg!(windows) {
            let all = ctl.find("*");
            for (id, n) in ids(&all) {
                if !well_formed(&id) {
                    problems.push(format!("{what}: {id} is not from the scheme"));
                }
                if n > 1 {
                    problems.push(format!("{what}: {id} is used {n} times"));
                }
            }
        }
    };
    check("start");
    for action in [
        "workspace::OpenNavigator",
        "workspace::OpenAccountManager",
        "workspace::OpenSettings",
        "workspace::OpenLog",
        "tab_group::SplitRight",
        "tab_group::Collapse",
        "palette::Open",
    ] {
        ctl.act(action);
        check(action);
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
