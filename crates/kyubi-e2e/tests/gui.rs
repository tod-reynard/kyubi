// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T1b, the GUI tier
//! ([testing-and-automation.md](../../../docs/testing-and-automation.md#tiers)):
//! the real `kyubi` automation build in a live window, driven from the
//! shell through `kyubi-ctl` alone, against the throwaway tuwunel that
//! `just e2e` starts and seeds.
//!
//! Every test here is `#[ignore]`d, so `just test` lists it as skipped.
//! `just e2e` builds the automation binaries and runs it with the fixture
//! in `KYUBI_E2E_FIXTURE` and the `kyubi-ctl` binary in `KYUBI_E2E_CTL`.
//! Without either variable a test fails; it never passes vacuously. Each
//! run uses an instance of its own, named after the seed's run ID, so no
//! earlier root can be stale, and the root is removed afterwards.
//!
//! Windows launch minimized unless `KYUBI_E2E_WINDOW` names another mode:
//! Linux CI sets `shown`, since Xvfb has no window manager to draw a
//! minimized window (Q89, Q100). `screenshot` is asserted only on Windows
//! and macOS, where kyubi-ctl builds it; elsewhere the test prints what the
//! call returned.

use std::collections::BTreeMap;
use std::io::{BufRead as _, BufReader, Read as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use kyubi_e2e_peer::{Fixture, Peer};
use serde_json::{Value, json};

/// `kyubi-ctl` for one instance of a scenario, `default` unless a test
/// names another.
struct Ctl {
    exe: PathBuf,
    fixture_file: PathBuf,
    fixture: &'static str,
    instance: String,
    /// The instance's data root, once `launch` named it.
    root: Option<PathBuf>,
}

impl Ctl {
    fn new(fixture: &Fixture) -> Self {
        let exe = std::env::var_os("KYUBI_E2E_CTL")
            .map(PathBuf::from)
            .expect("KYUBI_E2E_CTL should name the kyubi-ctl binary `just e2e` built");
        let fixture_file = std::env::var_os("KYUBI_E2E_FIXTURE")
            .map(PathBuf::from)
            .expect("KYUBI_E2E_FIXTURE should name the fixture file `just e2e` wrote");
        Self {
            exe,
            fixture_file,
            fixture: "default",
            instance: format!("gui-{}", fixture.run_id),
            root: None,
        }
    }

    /// Runs one subcommand and returns its JSON, or the error object and
    /// exit code it failed with.
    fn try_run(&self, args: &[&str]) -> Result<Value, (i32, Value)> {
        let out = Command::new(&self.exe)
            .args(["--fixture", self.fixture, "--instance", &self.instance])
            .arg("--fixture-file")
            .arg(&self.fixture_file)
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

    /// Runs one subcommand that must succeed.
    #[expect(
        clippy::panic,
        reason = "a test helper: a subcommand that fails fails the test, with its output"
    )]
    fn run(&self, args: &[&str]) -> Value {
        self.try_run(args)
            .unwrap_or_else(|(code, value)| panic!("kyubi-ctl {args:?} exited {code}: {value}"))
    }

    fn act(&self, action: &str, args: Option<Value>) {
        let args = args.map(|a| a.to_string());
        let mut argv = vec!["do", action];
        if let Some(args) = args.as_deref() {
            argv.push(args);
        }
        self.run(&argv);
    }

    fn snapshot(&self) -> Value {
        self.run(&["snapshot", "--unredacted"])
    }

    /// Polls the unredacted snapshot until `check` finds what it wants.
    fn until<T>(&self, what: &str, within: Duration, check: impl Fn(&Value) -> Option<T>) -> T {
        let started = Instant::now();
        loop {
            let snapshot = self.snapshot();
            if let Some(found) = check(&snapshot) {
                return found;
            }
            assert!(
                started.elapsed() < within,
                "timed out waiting for {what}; last snapshot: {snapshot}"
            );
            pause(Duration::from_millis(250));
        }
    }
}

impl Drop for Ctl {
    /// Shuts the app down and removes the instance's root, on success and
    /// on failure alike.
    fn drop(&mut self) {
        let _shutdown = self.try_run(&["shutdown"]);
        if let Some(root) = self.root.take() {
            pause(Duration::from_secs(1));
            let _removed = std::fs::remove_dir_all(root);
        }
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "a blocking test polling another process; there is no executor here"
)]
pub(super) fn pause(d: Duration) {
    std::thread::sleep(d);
}

/// How `launch` shows the window: `KYUBI_E2E_WINDOW`, or `minimized`.
fn window_mode() -> String {
    std::env::var("KYUBI_E2E_WINDOW").unwrap_or_else(|_| "minimized".to_owned())
}

/// Whether kyubi-ctl's `screenshot` is built on this platform.
const SCREENSHOTS: bool = cfg!(any(windows, target_os = "macos"));

fn fixture() -> Fixture {
    let path = std::env::var_os("KYUBI_E2E_FIXTURE")
        .map(PathBuf::from)
        .expect("KYUBI_E2E_FIXTURE should name the fixture file `just e2e` wrote");
    Fixture::load(&path).expect("the fixture file should load")
}

/// Every panel in the snapshot's regions, depth first.
fn panels(snapshot: &Value) -> Vec<&Value> {
    fn walk<'a>(node: &'a Value, out: &mut Vec<&'a Value>) {
        if let Some(panels) = node.get("panels").and_then(Value::as_array) {
            out.extend(panels);
        }
        if let Some(children) = node.get("children").and_then(Value::as_array) {
            for child in children {
                walk(child, out);
            }
        }
    }
    let mut out = Vec::new();
    for region in snapshot["regions"].as_array().into_iter().flatten() {
        walk(&region["tree"], &mut out);
    }
    out
}

/// The view model of the panel of `kind`, the first one found.
fn model<'a>(snapshot: &'a Value, kind: &str) -> Option<&'a Value> {
    panels(snapshot)
        .into_iter()
        .filter_map(|p| p.get("model"))
        .find(|m| m["kind"] == kind)
}

/// The timeline models, by the account they are bound to.
fn timeline_of<'a>(snapshot: &'a Value, account: &str) -> Option<&'a Value> {
    panels(snapshot)
        .into_iter()
        .filter_map(|p| p.get("model"))
        .find(|m| m["kind"] == "timeline" && m["account"] == account)
}

/// The names of the navigator's entries, once it browses `account` and
/// lists something.
fn entry_names(snapshot: &Value, account: &str) -> Option<Vec<String>> {
    let nav = model(snapshot, "navigator")?;
    if nav["account"] != account {
        return None;
    }
    let names: Vec<String> = nav["entries"]
        .as_array()?
        .iter()
        .filter_map(|e| e["name"].as_str().map(str::to_owned))
        .collect();
    (!names.is_empty()).then_some(names)
}

/// The row of `text` in a timeline model, if it is there.
fn row<'a>(timeline: &'a Value, text: &str) -> Option<&'a Value> {
    timeline["rows"]
        .as_array()?
        .iter()
        .find(|r| r["text"] == text)
}

/// Browses `n` on the navigator's rail and opens `general` through it. The
/// pinned tab lists the rooms outside any space: `general`, and of
/// `others` any that an earlier test joined. It is polled until it lists
/// `general` and nothing else, never taken from the first list seen, and
/// `general` is selected by name.
fn open_general(ctl: &Ctl, n: usize, others: &[&str], open: &str) {
    let account = format!("acct:{n}");
    ctl.act("workspace::OpenNavigator", None);
    ctl.act("navigator::BrowseAccount", Some(json!({ "account": n })));
    ctl.until(
        "general and no space room in the pinned tab",
        Duration::from_secs(30),
        |s| {
            let names = entry_names(s, &account)?;
            (names.iter().any(|e| e == "general")
                && names
                    .iter()
                    .all(|e| e == "general" || others.contains(&e.as_str())))
            .then_some(())
        },
    );
    open_room(ctl, n, "general", open);
}

/// Types `text` into the focused timeline's composer, through the real
/// keymap, checks that this panel's draft holds it, and sends it.
fn send_from(ctl: &Ctl, account: &str, text: &str) {
    ctl.act("timeline::FocusComposer", None);
    ctl.run(&["type", text]);
    let chars = text.chars().count();
    ctl.until("the draft", Duration::from_secs(10), |s| {
        (timeline_of(s, account)?["draft_chars"].as_u64()? == chars as u64).then_some(())
    });
    ctl.act("composer::Send", None);
}

/// The `PanelId` of the timeline panel bound to `account`.
fn timeline_panel(snapshot: &Value, account: &str) -> Option<u64> {
    panels(snapshot)
        .into_iter()
        .find(|p| p["model"]["kind"] == "timeline" && p["model"]["account"] == account)
        .and_then(|p| p["id"].as_u64())
}

/// How many elements of the OS accessibility tree a selector matches,
/// polled until `ok` accepts the count; on a timeout, fails with every
/// `accessibility_id` the tree held, each poll's count and how long it
/// took, and the selector's count asked once more after that listing.
///
/// The extra figures are for the TODO item on this file's two-account
/// test failing on Windows ("vault removed from team"): twice the
/// 15 s wait for a composer timed out while the listing taken right after
/// held the composer's ID, and the message could not say whether every
/// poll answered 0 or one poll took the whole wait.
fn a11y_count(ctl: &Ctl, selector: &str, ok: impl Fn(u64) -> bool) -> u64 {
    let started = Instant::now();
    let mut polls: Vec<(u64, u128)> = Vec::new();
    loop {
        let asked = Instant::now();
        let n = ctl.run(&["a11y", "find", selector])["count"]
            .as_u64()
            .unwrap_or(0);
        polls.push((n, asked.elapsed().as_millis()));
        if ok(n) {
            return n;
        }
        if started.elapsed() > Duration::from_secs(15) {
            let all = ctl.run(&["a11y", "find", "*"]);
            let ids: Vec<&str> = all["elements"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|e| e["accessibility_id"].as_str())
                .collect();
            let again = ctl.run(&["a11y", "find", selector])["count"]
                .as_u64()
                .unwrap_or(0);
            assert!(
                ok(n),
                "{selector} matched {n}; polls (count, ms): {polls:?}; asked again after \
                 the listing: {again}; the tree's IDs: {ids:?}"
            );
            return n;
        }
        pause(Duration::from_millis(250));
    }
}

/// The accessibility IDs of the views that need accounts, read from the OS
/// tree (ui-and-keyboard.md, Accessibility), and `ValuePattern.SetValue`
/// on the composer reaching its draft (Q88). Windows only: xa11y reads no
/// AT-SPI `AccessibleId`, and the `a11y` tier covers Linux by name.
fn composer_and_rows_in_the_os_tree(ctl: &Ctl, account: &str) {
    if !cfg!(windows) {
        return;
    }
    let p = timeline_panel(&ctl.snapshot(), account).expect("the account's timeline panel");
    let composer = format!("kyubi.panel.timeline.{p}.composer");
    assert_eq!(
        a11y_count(ctl, &composer, |n| n == 1),
        1,
        "one composer input"
    );
    let rows = format!(r#"[automation_id^="kyubi.panel.timeline.{p}.row."]"#);
    assert!(
        a11y_count(ctl, &rows, |n| n > 0) > 0,
        "the timeline's rows carry their IDs"
    );
    assert!(
        a11y_count(ctl, r#"[automation_id*=".entry."]"#, |n| n > 0) > 0,
        "the navigator's entries carry their IDs"
    );
    let draft = "set through UIA";
    ctl.run(&["a11y", "set-value", &composer, draft]);
    ctl.until("the draft set through UIA", Duration::from_secs(10), |s| {
        (timeline_of(s, account)?["draft_chars"].as_u64()? == draft.chars().count() as u64)
            .then_some(())
    });
    ctl.run(&["a11y", "set-value", &composer, ""]);
    ctl.until("the draft emptied", Duration::from_secs(10), |s| {
        (timeline_of(s, account)?["draft_chars"].as_u64()? == 0).then_some(())
    });
}

/// The `a11y` tier's contract check (`a11y::contract`) over the views that
/// need accounts: two timeline panels with their rows and composers, and
/// the navigator with entries. GPUI's own tree is read on every platform
/// (`kyubi-ctl a11y dump`, which needs an AT-SPI bus on Linux); the OS
/// tree's `accessibility_id`s on Windows. The views are counted first, so
/// the check never passes over a tree that lacks them.
fn accessibility_contract(ctl: &Ctl, what: &str) {
    use super::a11y;
    let dump = ctl.run(&["a11y", "dump", "--unredacted"]);
    let nodes = a11y::nodes(&dump).expect("the dump has nodes");
    let count = |pick: &dyn Fn(&Value) -> bool| nodes.values().filter(|n| pick(n)).count();
    let feeds = count(&|n| a11y::role(n) == "Feed");
    let composers = count(&|n| a11y::role(n) == "MultilineTextInput");
    let entries = count(&|n| {
        a11y::role(n) == "ListBoxOption"
            && a11y::element_name(n).is_some_and(|e| e.starts_with("entry-"))
    });
    assert!(
        feeds >= 2,
        "{what}: two timelines' feeds in the tree, not {feeds}"
    );
    assert!(
        composers >= 2,
        "{what}: two composers in the tree, not {composers}"
    );
    assert!(entries >= 1, "{what}: the navigator's entries in the tree");
    let mut problems = a11y::contract(&dump);
    // Sync state is a `Status` per timeline panel ("Account 1: syncing"),
    // and the navigator's for the account it browses.
    for account in ["Account 1", "Account 2"] {
        let prefix = format!("{account}: ");
        if count(&|n| a11y::role(n) == "Status" && a11y::label(n).starts_with(&prefix)) == 0 {
            problems.push(format!("no sync Status for {account}"));
        }
    }
    // The composers draw the user ID and the room's address, and the
    // accounts' tooltips the user ID; the tree has neither (D92).
    for node in nodes.values() {
        let named = a11y::element_name(node).unwrap_or_default();
        let ours = a11y::role(node) == "MultilineTextInput"
            || ["composer-", "rail-", "entry-"]
                .iter()
                .any(|prefix| named.starts_with(prefix));
        if ours && node.to_string().contains(":hs.test") {
            problems.push(format!("{named} says a Matrix identifier"));
        }
    }
    // The rail markers are bound to `1` to `9` (`navigator::BrowseNthAccount`)
    // and carry that binding.
    let navigator = model_panel(&ctl.snapshot(), "navigator").expect("the navigator panel");
    for n in 1..=2 {
        let name = format!("rail-{navigator}-{n}");
        let marker = nodes
            .values()
            .find(|node| a11y::element_name(node) == Some(name.as_str()));
        match marker.map(a11y::shortcut) {
            None => problems.push(format!("no rail marker {name}")),
            Some(keys) if keys.map(str::trim) != Some(n.to_string().as_str()) => {
                problems.push(format!("rail marker {n} has the shortcut {keys:?}"));
            }
            Some(_) => {}
        }
    }
    if cfg!(windows) {
        let all = ctl.run(&["a11y", "find", "*"]);
        problems.extend(a11y::id_problems(
            all["elements"].as_array().map_or(&[][..], Vec::as_slice),
        ));
    }
    assert!(
        problems.is_empty(),
        "{what}: the accessibility contract is broken:\n{}",
        problems.join("\n")
    );
}

/// The contract check (`a11y::contract`) with one more view open, which
/// the `a11y` tier's empty fixture cannot open: GPUI's tree must hold at
/// least one element of the view drawn as `prefix...` with a selected
/// state, so the check never passes over a tree that lacks the view, and
/// every node with a selected state has its Click (D25). On Windows the OS
/// tree's `accessibility_id`s are checked too.
fn contract_with_view(ctl: &Ctl, what: &str, prefix: &str) {
    use super::a11y;
    // The tree follows the frame after the state the caller waited for.
    ctl.run(&["wait", "idle"]);
    let dump = ctl.run(&["a11y", "dump", "--unredacted"]);
    let nodes = a11y::nodes(&dump).expect("the dump has nodes");
    let selectable = nodes
        .values()
        .filter(|n| n.pointer("/aria/selected").is_some())
        .filter(|n| a11y::element_name(n).is_some_and(|e| e.starts_with(prefix)))
        .count();
    assert!(
        selectable >= 1,
        "{what}: no selectable {prefix}... element in the tree"
    );
    let mut problems = a11y::contract(&dump);
    if cfg!(windows) {
        let all = ctl.run(&["a11y", "find", "*"]);
        problems.extend(a11y::id_problems(
            all["elements"].as_array().map_or(&[][..], Vec::as_slice),
        ));
    }
    assert!(
        problems.is_empty(),
        "{what}: the accessibility contract is broken:\n{}",
        problems.join("\n")
    );
}

/// The verification panel's masked recovery-key field in a live window
/// (ui-and-keyboard.md, Accessibility, "Masked inputs publish no value"):
/// `verification::EnterRecoveryKey` opens it in account 1's panel, text
/// typed into it is held, and GPUI's tree has the field, labelled
/// "Recovery key", with no value and no text runs (`a11y::contract`'s
/// secret-field rule). The text is a placeholder, never a key, and is
/// never submitted: `verification::CancelRecoveryKey` closes the field.
fn recovery_key_field(ctl: &Ctl) {
    use super::a11y;
    ctl.act("verification::Open", Some(json!({ "account": 1 })));
    ctl.until(
        "account 1's verification panel",
        Duration::from_secs(30),
        |s| (focused_model(s)?["kind"] == "verification").then_some(()),
    );
    ctl.act("verification::EnterRecoveryKey", None);
    ctl.until("the recovery-key field", Duration::from_secs(10), |s| {
        (focused_model(s)?["recovery_entry_open"] == true).then_some(())
    });
    ctl.run(&["type", "not a key"]);
    ctl.run(&["wait", "idle"]);
    let dump = ctl.run(&["a11y", "dump", "--unredacted"]);
    let nodes = a11y::nodes(&dump).expect("the dump has nodes");
    let fields = nodes
        .values()
        .filter(|n| a11y::label(n) == "Recovery key")
        .count();
    assert_eq!(fields, 1, "one recovery-key field in the tree");
    let problems = a11y::contract(&dump);
    assert!(
        problems.is_empty(),
        "the recovery-key field: the accessibility contract is broken:\n{}",
        problems.join("\n")
    );
    if cfg!(windows) {
        let panel = model_panel(&ctl.snapshot(), "verification").expect("the verification panel");
        let id = format!("kyubi.panel.verification.{panel}.recovery_entry");
        let found = ctl.run(&["a11y", "find", &id]);
        assert_eq!(found["count"], 1, "the field in the OS tree: {found}");
        for element in found["elements"].as_array().into_iter().flatten() {
            assert!(
                element.get("value").is_none_or(|v| v.is_null() || v == ""),
                "the OS tree reads no value from the field: {element}"
            );
        }
    }
    ctl.act("verification::CancelRecoveryKey", None);
    ctl.until("the field closed", Duration::from_secs(10), |s| {
        (focused_model(s)?["recovery_entry_open"] == false).then_some(())
    });
    ctl.act("tab_group::Close", None);
}

/// The number of the first panel of `view` in the snapshot.
fn model_panel(snapshot: &Value, view: &str) -> Option<u64> {
    panels(snapshot)
        .into_iter()
        .find(|p| p["view"] == view)
        .and_then(|p| p["id"].as_u64())
}

/// UIA Select through the OS tree (Windows; xa11y reads no AT-SPI
/// `AccessibleId`), from account 1's focused timeline: on the rail marker
/// of account 1 while account 2 is browsed, it focuses the navigator
/// and browses that account; on the `team` space tab, it shows that tab.
/// Each element's Click handler dispatches `tab_group::ActivatePanel` and
/// then the action its keys reach (D25). A timeline row's handler is not
/// pressed: a row is an `Article`, on which UIA offers no `SelectionItem`
/// (`accesskit_windows` 0.34), so only AT-SPI's `click` reaches it
/// ([Q165](../../../docs/open-questions.md#for-the-user)). The browsed
/// account, its tab and the focus are put back afterwards.
fn selecting_through_the_os_tree(ctl: &Ctl) {
    if !cfg!(windows) {
        return;
    }
    let snapshot = ctl.snapshot();
    let back = snapshot["focus_panel"].as_u64().expect("a focused panel");
    let navigator = model_panel(&snapshot, "navigator").expect("the navigator panel");
    assert_ne!(back, navigator, "the navigator is not the focused panel");
    let browsed = model(&snapshot, "navigator").expect("the navigator")["account"]
        .as_str()
        .expect("the browsed account")
        .to_owned();
    // Account 2 browsed, so account 1's marker, whose `team` tab the test
    // read above, is the one not selected.
    ctl.act("navigator::BrowseAccount", Some(json!({ "account": 2 })));
    ctl.until("account 2 browsed", Duration::from_secs(10), |s| {
        (model(s, "navigator")?["account"] == "acct:2").then_some(())
    });
    let (other, n) = ("acct:1", 1);
    ctl.run(&[
        "a11y",
        "press",
        &format!("kyubi.panel.navigator.{navigator}.account.{n}"),
    ]);
    ctl.until(
        "the pressed account browsed in the focused navigator",
        Duration::from_secs(10),
        |s| {
            (s["focus_panel"].as_u64() == Some(navigator)
                && model(s, "navigator")?["account"] == other)
                .then_some(())
        },
    );

    let team = ctl.until("the team tab", Duration::from_secs(30), |s| {
        model(s, "navigator")?["tabs"]
            .as_array()?
            .iter()
            .find(|t| t["name"] == "team" && t["selected"] == false)?["ref"]
            .as_str()
            .map(str::to_owned)
    });
    let key = team.trim_start_matches("space:");
    ctl.run(&[
        "a11y",
        "press",
        &format!("kyubi.panel.navigator.{navigator}.tab.{key}"),
    ]);
    ctl.until("the team tab shown", Duration::from_secs(10), |s| {
        model(s, "navigator")?["tabs"]
            .as_array()?
            .iter()
            .any(|t| t["ref"] == team.as_str() && t["selected"] == true)
            .then_some(())
    });

    ctl.act("navigator::ShowTab", Some(json!({ "tab": "outside" })));
    let k = browsed.trim_start_matches("acct:");
    let k: usize = k.parse().expect("an account number");
    ctl.act("navigator::BrowseAccount", Some(json!({ "account": k })));
    ctl.act("tab_group::ActivatePanel", Some(json!({ "panel": back })));
    ctl.until(
        "focus and the browsed account back",
        Duration::from_secs(10),
        |s| {
            (s["focus_panel"].as_u64() == Some(back)
                && model(s, "navigator")?["account"] == browsed.as_str())
            .then_some(())
        },
    );
}

/// The settings editor's row of `key`.
fn setting<'a>(editor: &'a Value, key: &str) -> Option<&'a Value> {
    editor["rows"].as_array()?.iter().find(|r| r["key"] == key)
}

/// Gives `key` the value `text` in the focused settings editor, as a press
/// on its checkbox or on a value of its list does, or typed where its widget
/// is a field, then waits until the editor reports the write.
fn set_in_editor(ctl: &Ctl, key: &str, text: &str) -> Value {
    ctl.act("settings_editor::Select", Some(json!({ "key": key })));
    let widget = ctl.until("the setting's row", Duration::from_secs(10), |s| {
        let row = setting(model(s, "settings")?, key)?;
        (row["selected"] == true).then(|| row["widget"].clone())
    });
    if widget == "toggle" || widget == "choice" {
        ctl.act(
            "settings_editor::Set",
            Some(json!({ "key": key, "value": text })),
        );
        return ctl.until("the write", Duration::from_secs(10), |s| {
            let editor = model(s, "settings")?;
            editor["message"].is_string().then(|| editor.clone())
        });
    }
    ctl.act("settings_editor::Edit", None);
    ctl.run(&["type", text]);
    let chars = text.chars().count() as u64;
    ctl.until("the typed value", Duration::from_secs(10), |s| {
        let editor = model(s, "settings")?;
        (editor["editing"] == true && editor["draft_chars"] == chars).then_some(())
    });
    ctl.act("settings_editor::Apply", None);
    ctl.until("the write", Duration::from_secs(10), |s| {
        let editor = model(s, "settings")?;
        (editor["editing"] == false && editor["message"].is_string()).then(|| editor.clone())
    })
}

/// The window's settings editor, opened from account 1's timeline, edits
/// through `Settings::write`: each edit changes the file on disk by exactly its
/// key, and the snapshot shows the resolved value and where it came from.
fn edit_settings(ctl: &Ctl) {
    let config = ctl
        .root
        .as_ref()
        .expect("launch named the data root")
        .join(kyubi_core::dirs::CONFIG_DIR);
    // Whatever is focused, the settings are the window's (D660), editing
    // for its profile to begin with (D145).
    ctl.act("workspace::OpenSettings", None);
    let editor = ctl.until("the settings editor", Duration::from_secs(10), |s| {
        model(s, "settings").cloned()
    });
    assert!(editor["account"].is_null(), "{editor}");
    let targets: Vec<&str> = editor["targets"]
        .as_array()
        .expect("the targets")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert_eq!(
        targets,
        ["application", "profile:default", "acct:1", "acct:2"]
    );
    assert_eq!(editor["targets"][1]["selected"], true);
    assert_eq!(
        setting(&editor, "writing.composer.send_key").expect("a row")["origin"],
        "default"
    );

    // In the application file: two edits make it, the third changes one
    // key of two, and nothing else in the file moves.
    ctl.act(
        "settings_editor::SetTarget",
        Some(json!({ "scope": "application" })),
    );
    let file = config.join("settings.toml");
    let editor = set_in_editor(ctl, "writing.composer.send_key", "ctrl-enter");
    assert_eq!(editor["error"], false, "{editor}");
    let row = setting(&editor, "writing.composer.send_key").expect("a row");
    assert_eq!(row["value"], "\"ctrl-enter\"");
    assert_eq!(row["origin"], "application");
    assert_eq!(row["here"], "\"ctrl-enter\"");
    let editor = set_in_editor(ctl, "messages.timeline.show_membership_events", "false");
    assert_eq!(editor["error"], false, "{editor}");
    let before = std::fs::read_to_string(&file).expect("the application file");
    assert!(before.contains("send_key = \"ctrl-enter\""), "{before}");
    assert!(
        before.contains("show_membership_events = false"),
        "{before}"
    );
    let editor = set_in_editor(ctl, "writing.composer.send_key", "enter");
    assert_eq!(editor["error"], false, "{editor}");
    let after = std::fs::read_to_string(&file).expect("the application file");
    assert_eq!(
        after,
        before.replacen("\"ctrl-enter\"", "\"enter\"", 1),
        "the edit changed exactly one value"
    );
    let row = setting(&editor, "writing.composer.send_key").expect("a row");
    assert_eq!(row["value"], "\"enter\"");
    assert_eq!(row["origin"], "application");
    let row = setting(&editor, "messages.timeline.show_membership_events").expect("a row");
    assert_eq!(row["value"], "false");

    // In the account's file: the tag, which the rail's marker then shows.
    ctl.act(
        "settings_editor::SetTarget",
        Some(json!({ "scope": "account", "account": 1 })),
    );
    let editor = set_in_editor(ctl, "accounts.names.tag", "A1");
    assert_eq!(editor["error"], false, "{editor}");
    assert_eq!(editor["account"], "acct:1");
    let row = setting(&editor, "accounts.names.tag").expect("a row");
    assert_eq!(row["value"], "\"A1\"");
    assert_eq!(row["origin"], "account");
    // Sealed, in the account's data directory, and nothing beside the
    // application's file (D620).
    assert!(!config.join("accounts").exists());
    let sealed: Vec<PathBuf> = std::fs::read_dir(config.with_file_name("data").join("accounts"))
        .expect("the accounts' data directories")
        .filter_map(|e| e.ok().map(|e| e.path().join("settings.enc")))
        .filter(|file| file.exists())
        .collect();
    assert_eq!(sealed.len(), 1, "only account 1's settings were written");
    let bytes = std::fs::read(&sealed[0]).expect("account 1's settings");
    let shown = String::from_utf8_lossy(&bytes);
    assert!(!shown.contains("accounts.names") && !shown.contains("composer"));

    // A value its type accepts but the schema refuses reaches
    // `Settings::write` and comes back as its `WriteError`: the file is
    // untouched and the field stays open with the typed text.
    ctl.act(
        "settings_editor::Select",
        Some(json!({ "key": "accounts.names.tag" })),
    );
    ctl.act("settings_editor::Edit", None);
    ctl.run(&["type", "ABCD"]);
    ctl.until("the typed tag", Duration::from_secs(10), |s| {
        (model(s, "settings")?["draft_chars"] == 4).then_some(())
    });
    ctl.act("settings_editor::Apply", None);
    let editor = ctl.until("the write error", Duration::from_secs(10), |s| {
        model(s, "settings").cloned()
    });
    assert_eq!(editor["error"], true, "{editor}");
    assert_eq!(editor["editing"], true);
    assert_eq!(
        editor["message"],
        "the value does not fit the setting's schema"
    );
    assert_eq!(
        std::fs::read(&sealed[0]).expect("the file"),
        bytes,
        "a refused write leaves the file as it was"
    );
    // Moving the selection closes the field, so the typed text is never
    // applied to another setting.
    ctl.act("settings_editor::SelectNext", None);
    let editor = ctl.until("the closed field", Duration::from_secs(10), |s| {
        model(s, "settings").cloned()
    });
    assert_eq!(editor["editing"], false);
    assert_eq!(
        setting(&editor, "accounts.names.tag").expect("a row")["value"],
        "\"A1\""
    );
    // A setting that every profile shares is never refused: from the
    // account's tab it is written in the application file, and says so
    // (D145).
    assert_eq!(
        setting(&editor, "advanced.logs.filter").expect("a row")["set_in"],
        "application"
    );
    let editor = set_in_editor(ctl, "advanced.logs.filter", "info");
    assert_eq!(editor["error"], false, "{editor}");
    assert_eq!(editor["message"], "Saved Log filter for all profiles");
    let row = setting(&editor, "advanced.logs.filter").expect("a row");
    assert_eq!(row["here"], "\"info\"");
    let text = std::fs::read_to_string(&file).expect("the application file");
    assert!(text.contains("filter = \"info\""), "{text}");
    ctl.act("settings_editor::Reset", None);
    let editor = ctl.until("the reset", Duration::from_secs(10), |s| {
        let editor = model(s, "settings")?;
        setting(editor, "advanced.logs.filter")?["here"]
            .is_null()
            .then(|| editor.clone())
    });
    assert_eq!(editor["error"], false, "{editor}");
    let text = std::fs::read_to_string(&file).expect("the application file");
    assert!(!text.contains("filter ="), "{text}");

    // The search narrows the rows and keeps the selected one.
    ctl.act("settings_editor::FocusSearch", None);
    ctl.run(&["type", "@id:accounts.names.tag"]);
    ctl.until("the one setting found", Duration::from_secs(10), |s| {
        let editor = model(s, "settings")?;
        let rows = editor["rows"].as_array()?;
        (rows.len() == 1 && rows[0]["key"] == "accounts.names.tag").then_some(())
    });
    ctl.act("settings_editor::ClearSearch", None);
    ctl.until("every setting", Duration::from_secs(10), |s| {
        let editor = model(s, "settings")?;
        let rows = editor["rows"].as_array()?;
        (editor["total"] == rows.len() as u64
            && setting(editor, "advanced.logs.filter")?["selected"] == true)
            .then_some(())
    });

    // A file saved outside kyubi is in force at once, saved in place and
    // replaced as a text editor does (D533). Only here does a watch over
    // real directories meet the running app, in a root that had no
    // configuration directory when it started.
    let shown = |what: &str, value: &str| {
        ctl.until(what, Duration::from_secs(10), |s| {
            let row = setting(
                model(s, "settings")?,
                "messages.timeline.show_membership_events",
            )?;
            (row["value"] == value).then_some(())
        });
    };
    let text = std::fs::read_to_string(&file).expect("the application file");
    let turned = text.replacen(
        "show_membership_events = false",
        "show_membership_events = true",
        1,
    );
    assert_ne!(turned, text);
    std::fs::write(&file, turned).expect("saved in place");
    shown("the value saved in place", "true");
    let new = config.join("settings.toml.new");
    std::fs::write(&new, text).expect("written beside it");
    std::fs::rename(&new, &file).expect("replaced");
    shown("the value of the new file", "false");

    // The rail's marker shows the tag, and only account 1's.
    ctl.act("workspace::OpenNavigator", None);
    ctl.until("the tag on the rail", Duration::from_secs(10), |s| {
        let nav = model(s, "navigator")?;
        (nav["rail"][0]["tag"] == "A1" && nav["rail"][1]["tag"].is_null()).then_some(())
    });
}

/// The timeline model of `account` showing the room named `room`.
fn timeline_in<'a>(snapshot: &'a Value, account: &str, room: &str) -> Option<&'a Value> {
    panels(snapshot)
        .into_iter()
        .filter_map(|p| p.get("model"))
        .find(|m| m["kind"] == "timeline" && m["account"] == account && m["room_name"] == room)
}

/// The panel number of every timeline panel of `account`, with its room
/// name where it is known.
fn timelines_of(snapshot: &Value, account: &str) -> Vec<(u64, Option<String>)> {
    panels(snapshot)
        .into_iter()
        .filter_map(|p| {
            let m = p.get("model")?;
            (m["kind"] == "timeline" && m["account"] == account).then_some(())?;
            let room = m["room_name"].as_str().filter(|r| !r.is_empty());
            Some((p["id"].as_u64()?, room.map(str::to_owned)))
        })
        .collect()
}

/// The timeline panels of `account` with a known room that `before` did not
/// hold: a new panel, or one whose room changed. A panel that only gained
/// its room's name since is not among them.
fn added_timelines(
    snapshot: &Value,
    account: &str,
    before: &[(u64, Option<String>)],
) -> Vec<(u64, String)> {
    timelines_of(snapshot, account)
        .into_iter()
        .filter_map(|(id, room)| {
            let room = room?;
            let was = before.iter().find(|(b, _)| *b == id);
            match was {
                None => Some((id, room)),
                Some((_, Some(old))) if *old != room => Some((id, room)),
                Some(_) => None,
            }
        })
        .collect()
}

/// Browses `n` on the navigator's rail, waits until its pinned tab lists
/// `name`, moves the selection onto it and opens it with `open`.
///
/// The navigator's selection is a place in its list, not a room, so a
/// room list that reorders between the selection and the open opens
/// another room (gui-windows, run 49392378059, 2026-12-14; TODO.md, the
/// item on the navigator's selection when its list reorders). A timeline
/// panel of another room that the open adds is closed, and the room is
/// selected and opened again.
#[expect(
    clippy::panic,
    reason = "a test helper that fails the test with the rooms it opened instead"
)]
fn open_room(ctl: &Ctl, n: usize, name: &str, open: &str) {
    let account = format!("acct:{n}");
    let mut instead = Vec::new();
    for _ in 0..5 {
        let before = timelines_of(&ctl.snapshot(), &account);
        select_in_navigator(ctl, n, name);
        ctl.act(open, None);
        let wrong = ctl.until(
            &format!("a timeline panel the open of {name} added"),
            Duration::from_secs(60),
            |s| {
                let added = added_timelines(s, &account, &before);
                if added.iter().any(|(_, room)| room == name) {
                    return Some(None);
                }
                if let Some(other) = added.into_iter().next() {
                    return Some(Some(other));
                }
                // An open of a room a panel shows already adds none.
                before
                    .iter()
                    .any(|(_, room)| room.as_deref() == Some(name))
                    .then_some(None)
            },
        );
        let Some((panel, room)) = wrong else {
            return;
        };
        instead.push(room);
        ctl.act("tab_group::ActivatePanel", Some(json!({ "panel": panel })));
        ctl.act("tab_group::Close", None);
    }
    panic!("each open of {name} opened another room: {instead:?}");
}

/// Browses account `n` in the navigator and selects `name` in the pinned
/// tab that lists it, moving up or down from the selection, since a move stops at the
/// list's ends (NV-2, NV-3) and the list may reorder while it moves.
#[expect(
    clippy::panic,
    reason = "a test helper that fails the test with what it could not select"
)]
fn select_in_navigator(ctl: &Ctl, n: usize, name: &str) {
    let account = format!("acct:{n}");
    ctl.act("workspace::OpenNavigator", None);
    ctl.act("navigator::BrowseAccount", Some(json!({ "account": n })));
    // The scenario's direct room is on the tab of direct messages (D176).
    let tab = if name == "chat" { "direct" } else { "outside" };
    ctl.act("navigator::ShowTab", Some(json!({ "tab": tab })));
    ctl.until(
        &format!("{name} in the pinned tab"),
        Duration::from_secs(60),
        |s| {
            entry_names(s, &account)?
                .iter()
                .any(|e| e == name)
                .then_some(())
        },
    );
    for _ in 0..40 {
        let snapshot = ctl.snapshot();
        let entries = model(&snapshot, "navigator")
            .and_then(|nav| nav["entries"].as_array())
            .cloned()
            .unwrap_or_default();
        let at = entries.iter().position(|e| e["name"] == name);
        let selected = entries.iter().position(|e| e["selected"] == true);
        match (at, selected) {
            (Some(at), Some(selected)) if at == selected => return,
            (Some(at), Some(selected)) if at < selected => {
                ctl.act("navigator::SelectPrev", None);
            }
            _ => ctl.act("navigator::SelectNext", None),
        }
    }
    panic!("{name} could not be selected in the navigator");
}

/// Types `text` into the focused timeline's composer, as `send_from` does,
/// for the panel of `account` showing `room`.
fn send_in(ctl: &Ctl, account: &str, room: &str, text: &str) {
    ctl.act("timeline::FocusComposer", None);
    ctl.run(&["type", text]);
    let chars = text.chars().count() as u64;
    ctl.until("the draft", Duration::from_secs(10), |s| {
        (timeline_in(s, account, room)?["draft_chars"].as_u64()? == chars).then_some(())
    });
    ctl.act("composer::Send", None);
}

/// The local key pool in the window (D46). `kyubi-a` sends in the
/// encrypted room `vault` before `kyubi-b` is invited, so B's device never
/// gets the key. B's panel shows the message decrypted with A's keys, with
/// the shared-key badge naming Account 1. Replying as B asks first, and
/// cancelling sends nothing; continuing sends the reply. With
/// `security.key_pool.enabled` off in the profile the row is undecryptable.
fn key_pool(ctl: &Ctl, fixture: &Fixture) {
    ctl.run(&["peer", "peer-a", "invite", "vault", "kyubi-a"]);
    ctl.run(&["peer", "kyubi-a", "join", "vault"]);
    open_room(ctl, 1, "vault", "navigator::OpenTab");
    let secret = format!("pooled from kyubi-a {}", fixture.run_id);
    send_in(ctl, "acct:1", "vault", &secret);
    ctl.until("A's message sent", Duration::from_secs(60), |s| {
        let a = timeline_in(s, "acct:1", "vault")?;
        matches!(row(a, &secret)?["state"].as_str(), Some("sent" | "remote")).then_some(())
    });

    // B is invited only now: A's session was never shared with B.
    ctl.run(&["peer", "peer-a", "invite", "vault", "kyubi-b"]);
    ctl.run(&["peer", "kyubi-b", "join", "vault"]);
    open_room(ctl, 2, "vault", "navigator::OpenRight");
    let pooled = ctl.until("B's row from the pool", Duration::from_secs(90), |s| {
        let b = timeline_in(s, "acct:2", "vault")?;
        let r = row(b, &secret)?;
        (r["pool"]["state"] == "shown").then(|| r.clone())
    });
    // The badge names the decrypting account by its label and rail place,
    // never by a Matrix identifier.
    assert_eq!(pooled["pool"]["by"], "acct:1");
    assert_eq!(pooled["pool"]["by_label"], "Account 1");
    assert_eq!(
        pooled["pool"]["text"],
        "Decrypted with keys from your account Account 1"
    );
    assert_eq!(pooled["undecryptable"], false);
    let reference = pooled["ref"].as_str().expect("the row's ref").to_owned();

    // Select the pooled row in B's panel, which has focus.
    let mut found = false;
    for _ in 0..30 {
        let snapshot = ctl.snapshot();
        if timeline_in(&snapshot, "acct:2", "vault").is_some_and(|b| b["selected"] == reference) {
            found = true;
            break;
        }
        ctl.act("timeline::SelectPrevRow", None);
    }
    assert!(found, "the pooled row could not be selected");

    // Replying asks first, naming both accounts; cancelling sets nothing.
    ctl.act("timeline::Reply", None);
    let b = ctl.until("the confirmation", Duration::from_secs(10), |s| {
        let b = timeline_in(s, "acct:2", "vault")?;
        b["confirm"].is_object().then(|| b.clone())
    });
    assert_eq!(b["confirm"]["action"], "reply");
    assert_eq!(b["confirm"]["by"], "acct:1");
    assert_eq!(b["confirm"]["row"], reference.as_str());
    let text = b["confirm"]["text"].as_str().expect("the dialog's text");
    assert!(
        text.contains("Account 1") && text.contains("Account 2"),
        "the dialog names both accounts: {text}"
    );
    assert!(b["reply_to"].is_null(), "nothing is set before the answer");
    ctl.act("pooled_row::Cancel", None);
    ctl.until("the confirmation gone", Duration::from_secs(10), |s| {
        let b = timeline_in(s, "acct:2", "vault")?;
        (b["confirm"].is_null() && b["reply_to"].is_null()).then_some(())
    });
    // Continuing makes the next message the reply, sent as B.
    ctl.act("timeline::Reply", None);
    ctl.until("the confirmation again", Duration::from_secs(10), |s| {
        timeline_in(s, "acct:2", "vault")?["confirm"]
            .is_object()
            .then_some(())
    });
    ctl.act("pooled_row::Continue", None);
    ctl.until("the reply target", Duration::from_secs(10), |s| {
        let b = timeline_in(s, "acct:2", "vault")?;
        (b["confirm"].is_null() && b["reply_to"] == reference.as_str()).then_some(())
    });
    let reply = format!("reply from kyubi-b {}", fixture.run_id);
    send_in(ctl, "acct:2", "vault", &reply);
    ctl.until("B's reply sent", Duration::from_secs(60), |s| {
        let b = timeline_in(s, "acct:2", "vault")?;
        (matches!(row(b, &reply)?["state"].as_str(), Some("sent" | "remote"))
            && b["reply_to"].is_null())
        .then_some(())
    });

    // `security.key_pool.enabled` off in the profile: B's row reverts at once.
    ctl.act("workspace::OpenSettings", None);
    ctl.until("the settings editor", Duration::from_secs(10), |s| {
        model(s, "settings").map(|_| ())
    });
    ctl.act(
        "settings_editor::SetTarget",
        Some(json!({ "scope": "profile" })),
    );
    ctl.act(
        "settings_editor::Set",
        Some(json!({ "key": "security.key_pool.enabled", "value": "false" })),
    );
    let editor = ctl.until("the write", Duration::from_secs(10), |s| {
        let editor = model(s, "settings")?;
        (editor["editing"] == false && editor["message"].is_string()).then(|| editor.clone())
    });
    assert_eq!(editor["error"], false, "{editor}");
    let reverted = ctl.until("B's row undecryptable", Duration::from_secs(30), |s| {
        let b = timeline_in(s, "acct:2", "vault")?;
        let rows = b["rows"].as_array()?;
        rows.iter()
            .find(|r| r["ref"] == reference.as_str())
            .cloned()
            .filter(|r| r["undecryptable"] == true && r["pool"].is_null())
    });
    assert!(
        reverted["text"].is_null(),
        "no plaintext is left in the row"
    );
}

/// Two fixture accounts live in one window: each opens the shared room in
/// its own timeline panel, side by side, and sends from its own composer.
/// A scripted peer reads both messages with the right sender for each and
/// replies, and each panel shows the reply in its own account's timeline.
/// The settings editor then edits through `Settings::write`, and the local
/// key pool shows, in the second account's panel, a message only the first
/// account's keys decrypt ([`key_pool`]).
#[test]
#[ignore = "needs the T1b homeserver and the automation build; run it through `just e2e`"]
fn two_accounts_send_read_and_pool_keys_in_their_own_panels() {
    let fixture = fixture();
    let mut ctl = Ctl::new(&fixture);
    let window = window_mode();
    let launched = ctl.run(&["launch", "--window", &window, "--timeout", "120"]);
    ctl.root = launched["data_root"].as_str().map(PathBuf::from);
    assert_eq!(launched["fixture_session"], true);

    // Each account is started by its own explicit login (D11).
    let a = ctl.run(&["fixture", "login", "kyubi-a", "--timeout", "90s"]);
    let b = ctl.run(&["fixture", "login", "kyubi-b", "--timeout", "90s"]);
    assert_eq!(a["account"], "acct:1");
    assert_eq!(b["account"], "acct:2");
    // Each recovered with its seeded key, so either sends encrypted.
    assert_eq!(a["recovery"], "recovered", "{a}");
    assert_eq!(b["recovery"], "recovered", "{b}");

    // A `wait text` that times out leaves the endpoint answering the calls
    // after it (a live session reported otherwise on 2026-12-04; the calls
    // there named another root).
    let (code, timed_out) = ctl
        .try_run(&["wait", "text", "text that no view shows", "--timeout", "3s"])
        .expect_err("a wait for text nothing shows times out");
    assert_eq!(code, 1, "{timed_out}");
    assert_eq!(timed_out["error"]["kind"], "Timeout");
    ctl.run(&["wait", "idle"]);

    // The navigator: a marker per account on the rail, the two pinned tabs
    // and the space `team` as tabs, and each tab's own rooms.
    ctl.act("workspace::OpenNavigator", None);
    ctl.act("navigator::BrowseAccount", Some(json!({ "account": 1 })));
    let tabs = ctl.until("the space tab", Duration::from_secs(30), |s| {
        let nav = model(s, "navigator")?;
        let tabs = nav["tabs"].as_array()?;
        (tabs.len() == 3 && tabs[2]["name"] == "team").then(|| tabs.clone())
    });
    assert_eq!(tabs[0]["ref"], "tab:outside");
    assert_eq!(tabs[1]["ref"], "tab:direct");
    assert_eq!(tabs[0]["selected"], true);
    let snapshot = ctl.snapshot();
    let nav = model(&snapshot, "navigator").expect("the navigator is open");
    let rail: Vec<&str> = nav["rail"]
        .as_array()
        .expect("the rail")
        .iter()
        .filter_map(|r| r["ref"].as_str())
        .collect();
    assert_eq!(rail, ["acct:1", "acct:2"]);
    // A marker carries no colour of its own (D140). No tag is set yet.
    assert!(nav["rail"][0].get("colour").is_none());
    assert!(nav["rail"][0]["tag"].is_null());
    // The tab keys, through the real keymap with the navigator focused.
    ctl.run(&["keys", "]"]);
    ctl.run(&["keys", "]"]);
    ctl.until(
        "planning alone in the team tab",
        Duration::from_secs(30),
        |s| {
            let nav = model(s, "navigator")?;
            (nav["tabs"][2]["selected"] == true && entry_names(s, "acct:1")? == ["planning"])
                .then_some(())
        },
    );
    ctl.run(&["keys", "["]);
    ctl.run(&["keys", "["]);

    // `general` through each account, the second beside the first. After
    // the kyubi-ctl test (`just e2e --tier gui-order`) `kyubi-b`'s pinned
    // tab lists `cellar` too, which that test joined.
    open_general(&ctl, 1, &[], "navigator::OpenTab");
    open_general(&ctl, 2, &["cellar"], "navigator::OpenRight");
    let snapshot = ctl.until("two timeline panels", Duration::from_secs(30), |s| {
        (timeline_of(s, "acct:1").is_some() && timeline_of(s, "acct:2").is_some())
            .then(|| s.clone())
    });
    let centre = &snapshot["regions"][0];
    assert_eq!(centre["region"], "centre");
    assert_eq!(centre["tree"]["kind"], "split");
    assert_eq!(centre["tree"]["axis"], "horizontal", "side by side");
    let groups: Vec<&str> = centre["tree"]["children"]
        .as_array()
        .expect("the split's children")
        .iter()
        .filter_map(|g| g["panels"][0]["model"]["account"].as_str())
        .collect();
    assert_eq!(
        groups,
        ["acct:1", "acct:2"],
        "one account's panel in each group"
    );

    // The focused panel is account 2's, opened last; then account 1's.
    let text_b = format!("hello from kyubi-b {}", fixture.run_id);
    let text_a = format!("hello from kyubi-a {}", fixture.run_id);
    send_from(&ctl, "acct:2", &text_b);
    ctl.act("tab_group::FocusLeft", None);
    send_from(&ctl, "acct:1", &text_a);
    composer_and_rows_in_the_os_tree(&ctl, "acct:1");
    accessibility_contract(&ctl, "two timelines and the navigator");
    selecting_through_the_os_tree(&ctl);

    // Of a room's ordinary messages none notifies by default (D500).
    ctl.act("notifications::SetLevel", Some(json!({ "level": "all" })));
    notify_of_what_is_on_screen(&ctl);

    // A scripted peer reads each message with its own sender.
    let read_a = ctl.run(&[
        "peer",
        "peer-a",
        "wait",
        "general",
        &text_a,
        "--timeout",
        "60s",
    ]);
    let read_b = ctl.run(&[
        "peer",
        "peer-a",
        "wait",
        "general",
        &text_b,
        "--timeout",
        "60s",
    ]);
    assert_eq!(read_a["from"], "user:kyubi-a");
    assert_eq!(read_b["from"], "user:kyubi-b");

    // The peer replies; each panel shows it in its own account's timeline.
    let reply = format!("reply from peer-a {}", fixture.run_id);
    ctl.run(&["peer", "peer-a", "send", "general", &reply]);
    let snapshot = ctl.until("the reply in both panels", Duration::from_secs(60), |s| {
        let a = timeline_of(s, "acct:1")?;
        let b = timeline_of(s, "acct:2")?;
        (row(a, &reply).is_some()
            && row(b, &reply).is_some()
            && row(a, &text_b).is_some()
            && row(b, &text_a).is_some())
        .then(|| s.clone())
    });
    let a = timeline_of(&snapshot, "acct:1").expect("account 1's panel");
    let b = timeline_of(&snapshot, "acct:2").expect("account 2's panel");
    // The snapshot names each panel's account, and they differ.
    assert_eq!(a["account_label"], "Account 1");
    assert_eq!(b["account_label"], "Account 2");
    // Each panel sees through its own account: its own message is `own`,
    // the other account's is not, and the reply is no one's.
    assert_eq!(row(a, &text_a).expect("a in a")["own"], true);
    assert_eq!(row(a, &text_b).expect("b in a")["own"], false);
    assert_eq!(row(b, &text_b).expect("b in b")["own"], true);
    assert_eq!(row(b, &text_a).expect("a in b")["own"], false);
    assert_eq!(row(a, &reply).expect("reply in a")["own"], false);
    assert_eq!(row(b, &reply).expect("reply in b")["own"], false);
    notifications_withheld(&ctl, &reply);

    thread_panel(&ctl, &reply);
    edit_settings(&ctl);
    key_pool(&ctl, &fixture);
    space_browser(&ctl);
    space_left_elsewhere(&ctl);
    report_from_navigator(&ctl);
    matrix_link(&ctl);
    hint_mode(&ctl);
    announcer(&ctl, &fixture);
    pinned_mark(&ctl, &reply);
    poll_dialog(&ctl);
    report_from_timeline_and_members(&ctl, &fixture);
    pins_and_the_event_panel(&ctl, &fixture);
    several_rooms(&ctl, &fixture);
    recovery_key_field(&ctl);

    if let Some(dir) = std::env::var_os("KYUBI_E2E_ARTIFACTS") {
        let file = Path::new(&dir).join(format!("gui-{}.png", fixture.run_id));
        let file = file.display().to_string();
        if SCREENSHOTS {
            let shot = ctl.run(&["screenshot", &file]);
            assert!(
                shot["width"].as_u64().unwrap_or(0) > 1,
                "a full-size screenshot"
            );
        } else {
            println!("screenshot here: {:?}", ctl.try_run(&["screenshot", &file]));
        }
    }
}

/// Reporting from the navigator (`reporting::ReportRoom`):
/// with `general` selected through account 1, the action opens the report
/// dialog in the navigator panel, whose snapshot gives it; the reason is
/// typed into its field, and the homeserver takes the report.
fn report_from_navigator(ctl: &Ctl) {
    select_in_navigator(ctl, 1, "general");
    let seen = last_log_seq(ctl);
    ctl.act("reporting::ReportRoom", None);
    let report = ctl.until(
        "the navigator's report dialog",
        Duration::from_secs(30),
        |s| {
            let report = &model(s, "navigator")?["report"];
            (!report.is_null()).then(|| report.clone())
        },
    );
    assert_eq!(report["subject"], "room");
    assert!(report["row"].is_null());
    let reason = "a T1b test report";
    ctl.run(&["type", reason]);
    let chars = reason.chars().count() as u64;
    ctl.until("the reason typed", Duration::from_secs(10), |s| {
        (model(s, "navigator")?["report"]["reason_chars"].as_u64()? == chars).then_some(())
    });
    ctl.act("report_dialog::Send", None);
    ctl.until("the dialog closed", Duration::from_secs(10), |s| {
        model(s, "navigator")?["report"].is_null().then_some(())
    });
    assert_eq!(
        report_outcome_after(ctl, seen),
        "account.report_sent",
        "the homeserver took it"
    );
}

/// The sequence number of the newest record in the app's log outline, or
/// 0 for none.
fn last_log_seq(ctl: &Ctl) -> u64 {
    ctl.run(&["logs"])["records"]
        .as_array()
        .and_then(|records| records.iter().filter_map(|r| r["seq"].as_u64()).max())
        .unwrap_or_default()
}

/// What became of a report sent after the log record `seen`: the status
/// line is not in the snapshot, so the actor's log outline names it, by
/// its event name alone (D22). Only records after `seen` count, so an
/// earlier report's outcome never answers for a later one.
fn report_outcome_after(ctl: &Ctl, seen: u64) -> String {
    let started = Instant::now();
    let since = seen.to_string();
    loop {
        let logs = ctl.run(&["logs", "--since", &since]);
        let names: Vec<String> = logs["records"].as_array().map_or_default(|records| {
            records
                .iter()
                .filter(|r| r["seq"].as_u64().is_some_and(|q| q > seen))
                .filter_map(|r| r["name"].as_str().map(str::to_owned))
                .filter(|n| n.starts_with("account.report_"))
                .collect()
        });
        if let Some(name) = names.first() {
            return name.clone();
        }
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "no report outcome in the logs"
        );
        pause(Duration::from_millis(500));
    }
}

/// Types `reason` into the open report dialog, waits until `model_of`'s
/// report holds it, and sends it with `report_dialog::Send`; the dialog
/// closes.
fn send_report(ctl: &Ctl, reason: &str, model_of: impl Fn(&Value) -> Option<Value>) {
    ctl.run(&["type", reason]);
    let chars = reason.chars().count() as u64;
    ctl.until("the reason typed", Duration::from_secs(10), |s| {
        (model_of(s)?["report"]["reason_chars"].as_u64()? == chars).then_some(())
    });
    ctl.act("report_dialog::Send", None);
    ctl.until("the dialog closed", Duration::from_secs(10), |s| {
        model_of(s)?["report"].is_null().then_some(())
    });
}

/// The focused panel's model.
fn focused_model(snapshot: &Value) -> Option<&Value> {
    let focus = snapshot["focus_panel"].as_u64()?;
    panels(snapshot)
        .into_iter()
        .find(|p| p["id"].as_u64() == Some(focus))
        .and_then(|p| p.get("model"))
}

/// The members view of `account` showing `room`.
fn members_of<'a>(snapshot: &'a Value, account: &str, room: &str) -> Option<&'a Value> {
    panels(snapshot)
        .into_iter()
        .filter_map(|p| p.get("model"))
        .find(|m| m["kind"] == "members" && m["account"] == account && m["room_name"] == room)
}

/// Reporting from a timeline panel and from the members view (Reporting
/// module, the T1b steps of TODO.md's "Reporting: the rest of the module").
/// `peer-a` invites `kyubi-a` to the seeded `hall`, which joins through
/// `kyubi-ctl peer kyubi-a join`, and sends a message there. In account
/// 1's `hall` timeline, `reporting::ReportEvent` on that row opens the timeline's report
/// dialog for the event, and the homeserver takes the report. Then
/// `timeline::OpenMembers` opens the room's members view through account
/// 1, which lists `peer-a`, `peer-b` (a moderator at level 50, as seeded)
/// and the account itself; `reporting::ReportUser` on a member other than the account
/// opens the members view's report dialog for that member, and the
/// homeserver takes that report too.
#[expect(
    clippy::panic,
    reason = "a T1b step: a member that cannot be selected fails the test"
)]
fn report_from_timeline_and_members(ctl: &Ctl, fixture: &Fixture) {
    ctl.run(&["peer", "peer-a", "invite", "hall", "kyubi-a"]);
    ctl.run(&["peer", "kyubi-a", "join", "hall"]);
    let text = format!("hall message {}", fixture.run_id);
    ctl.run(&["peer", "peer-a", "send", "hall", &text]);
    focus_room(ctl, 1, "hall");
    let reference = ctl.until("the peer's row in the hall", Duration::from_secs(60), |s| {
        let hall = focused_timeline(s, "acct:1", "hall")?;
        row(hall, &text)?["ref"].as_str().map(str::to_owned)
    });
    select_row(ctl, "acct:1", "hall", &reference);

    // The event, from the timeline panel.
    let seen = last_log_seq(ctl);
    ctl.act("reporting::ReportEvent", None);
    let report = ctl.until(
        "the timeline's report dialog",
        Duration::from_secs(30),
        |s| {
            let report = &focused_timeline(s, "acct:1", "hall")?["report"];
            (!report.is_null()).then(|| report.clone())
        },
    );
    assert_eq!(report["subject"], "event");
    assert_eq!(report["row"], reference.as_str(), "the selected row");
    send_report(ctl, "a T1b test report of an event", |s| {
        focused_timeline(s, "acct:1", "hall").cloned()
    });
    assert_eq!(
        report_outcome_after(ctl, seen),
        "account.report_sent",
        "the homeserver took the event's report"
    );

    // A member, from the members view.
    ctl.act("timeline::OpenMembers", None);
    let listed = ctl.until("the hall's members", Duration::from_secs(60), |s| {
        let view = members_of(s, "acct:1", "hall")?;
        let members = view["members"].as_array()?;
        (view["state"] == "shown" && members.len() >= 3).then(|| view.clone())
    });
    assert_eq!(listed["membership"], "joined");
    let members = listed["members"].as_array().expect("the members");
    assert_eq!(
        members.iter().filter(|m| m["own"] == true).count(),
        1,
        "the account itself, once: {listed}"
    );
    assert!(
        members
            .iter()
            .any(|m| m["role"] == "moderator" && m["power"] == 50),
        "peer-b, a moderator at level 50: {listed}"
    );
    // Focus the members view, should the open not have moved focus there.
    let mut focused = false;
    for step in 0..24 {
        let snapshot = ctl.snapshot();
        if focused_model(&snapshot).is_some_and(|m| m["kind"] == "members") {
            focused = true;
            break;
        }
        if step % 8 == 7 {
            ctl.act("tab_group::ToggleDockFocus", None);
        } else {
            ctl.act("tab_group::FocusNext", None);
        }
    }
    assert!(focused, "the members view could not be focused");
    // Select a member other than the account.
    let mut member = None;
    for _ in 0..10 {
        let snapshot = ctl.snapshot();
        let view = members_of(&snapshot, "acct:1", "hall").unwrap_or(&Value::Null);
        let selected = view["selected"].as_str().map(str::to_owned);
        let own = view["members"]
            .as_array()
            .and_then(|m| m.iter().find(|m| m["ref"].as_str() == selected.as_deref()))
            .map(|m| m["own"] == true);
        if own == Some(false) {
            member = selected;
            break;
        }
        ctl.act("members::SelectNext", None);
    }
    let Some(member) = member else {
        panic!("no member other than the account could be selected");
    };
    let seen = last_log_seq(ctl);
    ctl.act("reporting::ReportUser", None);
    let report = ctl.until(
        "the members view's report dialog",
        Duration::from_secs(30),
        |s| {
            let report = &members_of(s, "acct:1", "hall")?["report"];
            (!report.is_null()).then(|| report.clone())
        },
    );
    assert_eq!(report["subject"], "user", "{report}");
    let view = members_of(&ctl.snapshot(), "acct:1", "hall")
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(view["selected"], member.as_str(), "the member selected");
    send_report(ctl, "a T1b test report of a member", |s| {
        members_of(s, "acct:1", "hall").cloned()
    });
    assert_eq!(
        report_outcome_after(ctl, seen),
        "account.report_sent",
        "the homeserver took the member's report"
    );
    contract_with_view(ctl, "the members view", "members-");
    pressing_a_member_selects_it(ctl, &member);
}

/// On Windows, UIA Select through the OS tree on a member other than the
/// selected one (a `ListItem`, which offers `SelectionItem`): its Click
/// handler dispatches `tab_group::ActivatePanel` and `members::Select`, and
/// the snapshot then has that member selected. xa11y reads no AT-SPI
/// `AccessibleId`, so Linux leaves it out.
fn pressing_a_member_selects_it(ctl: &Ctl, selected: &str) {
    if !cfg!(windows) {
        return;
    }
    let snapshot = ctl.snapshot();
    let panel = model_panel(&snapshot, "members").expect("the members panel");
    let other = members_of(&snapshot, "acct:1", "hall")
        .and_then(|v| v["members"].as_array())
        .and_then(|m| m.iter().find(|m| m["ref"] != selected))
        .and_then(|m| m["ref"].as_str())
        .map(str::to_owned)
        .expect("a member besides the selected one");
    let key = other.trim_start_matches("user:");
    ctl.run(&[
        "a11y",
        "press",
        &format!("kyubi.panel.members.{panel}.member.{key}"),
    ]);
    ctl.until(
        "the pressed member selected",
        Duration::from_secs(10),
        |s| (members_of(s, "acct:1", "hall")?["selected"] == other.as_str()).then_some(()),
    );
}

/// Turns `notifications.messages.when_on_screen` on in the application file. Both
/// panels show the peer's reply, and where the window is active, as a press
/// through the OS tree makes it on Windows, such a message notifies only
/// with this setting (D508).
fn notify_of_what_is_on_screen(ctl: &Ctl) {
    const KEY: &str = "notifications.messages.when_on_screen";
    ctl.act("workspace::OpenSettings", None);
    ctl.until("the settings editor", Duration::from_secs(10), |s| {
        model(s, "settings").map(|_| ())
    });
    ctl.act(
        "settings_editor::SetTarget",
        Some(json!({ "scope": "application" })),
    );
    let editor = set_in_editor(ctl, KEY, "true");
    assert_eq!(editor["error"], false, "{editor}");
    assert_eq!(setting(&editor, KEY).expect("a row")["value"], "true");
    ctl.act("tab_group::Close", None);
    ctl.until("account 1's panel again", Duration::from_secs(10), |s| {
        (focused_model(s)?["account"] == "acct:1").then_some(())
    });
}

/// An automation session posts no desktop notification (`kyubi_ui::notify`,
/// `Delivery::Withheld`): the peer's reply is one the core says to show,
/// and the snapshot counts it as withheld, with nothing posted to the
/// operating system. What it would have said is in the snapshot: at the
/// default `notifications.details.content = generic` it names an account and not
/// the message's text (NT-2, NT-15).
fn notifications_withheld(ctl: &Ctl, reply: &str) {
    let notifications = ctl.until("a withheld notification", Duration::from_secs(60), |s| {
        let n = &s["notifications"];
        (n["withheld"].as_u64()? > 0 && n["latest_title"].is_string()).then(|| n.clone())
    });
    assert_eq!(notifications["delivery"], "withheld");
    assert_eq!(notifications["posted"], 0, "nothing reached the OS");
    let title = notifications["latest_title"].as_str().unwrap_or_default();
    let body = notifications["latest_body"].as_str().unwrap_or_default();
    assert!(
        !title.is_empty() || !body.is_empty(),
        "the latest notification's text: {notifications}"
    );
    assert!(
        !title.contains(reply) && !body.contains(reply),
        "a generic notification holds no message text: {notifications}"
    );
    assert!(
        title.contains("Account") || body.contains("Account"),
        "it names the account (notifications.details.show_account): {notifications}"
    );
}

/// The pinned mark through `kyubi-ctl`: `peer-a`, who made `general`, pins
/// the peer's reply, and account 1's row for it says `pinned` (pins
/// module; the actor follows the room's pinned events).
fn pinned_mark(ctl: &Ctl, reply: &str) {
    ctl.run(&[
        "peer",
        "peer-a",
        "pin",
        "general",
        reply,
        "--timeout",
        "60s",
    ]);
    ctl.until("the reply marked pinned", Duration::from_secs(60), |s| {
        let a = timeline_of(s, "acct:1")?;
        (row(a, reply)?["pinned"] == true).then_some(())
    });
    // The pinned-events list, shown above `general`'s rows, under the
    // contract; then hidden again.
    focus_room(ctl, 1, "general");
    ctl.act("timeline::ShowPinned", None);
    ctl.until("the pinned list", Duration::from_secs(60), |s| {
        let pinned = &focused_timeline(s, "acct:1", "general")?["pinned"];
        (!pinned["entries"].as_array()?.is_empty()).then_some(())
    });
    contract_with_view(ctl, "the pinned-events list", "pinned-");
    ctl.act("timeline::ShowPinned", None);
    ctl.until("the pinned list hidden", Duration::from_secs(30), |s| {
        pinned_list(s, "acct:1", "general").is_none().then_some(())
    });
}

/// The text of the message `peer-a` pinned when it seeded `archive`
/// (`kyubi-e2e-seed`, `seed_default`).
const ARCHIVE_PINNED: &str = "the archive's pinned message";

/// The pinned-events list of `account`'s focused `room` timeline, while it
/// is shown.
fn pinned_list<'a>(snapshot: &'a Value, account: &str, room: &str) -> Option<&'a Value> {
    let list = &focused_timeline(snapshot, account, room)?["pinned"];
    (!list.is_null()).then_some(list)
}

/// The text of the shown list's selected entry.
fn selected_entry_text(list: &Value) -> Option<String> {
    let selected = list["selected"].as_str()?;
    list["entries"]
        .as_array()?
        .iter()
        .find(|e| e["reference"] == selected)
        .and_then(|e| e["text"].as_str())
        .map(str::to_owned)
}

/// One message to rooms of two accounts (the broadcast module; D132). With
/// a draft in account 1's `general`, `broadcast::Open` lists the rooms with
/// `general` alone ticked. The filter finds `planning` under both accounts,
/// and account 2's is ticked. Sending asks first, naming each account's
/// count, and nothing has left the composer until the answer. After it,
/// `peer-a` reads the text in `general` from `kyubi-a` and in `planning`
/// from `kyubi-b`, and the log names the steps.
fn several_rooms(ctl: &Ctl, fixture: &Fixture) {
    let staged = |s: &Value, stage: &str| {
        let flow = &s["broadcast"]["flow"];
        (flow["stage"] == stage).then(|| flow.clone())
    };
    let within = Duration::from_secs(30);

    open_room(ctl, 1, "general", "navigator::OpenTab");
    focus_room(ctl, 1, "general");
    let seen = last_log_seq(ctl);
    let text = format!("to several rooms {}", fixture.run_id);
    let chars = text.chars().count() as u64;
    ctl.act("timeline::FocusComposer", None);
    ctl.run(&["type", &text]);
    ctl.act("broadcast::Open", None);
    let flow = ctl.until("the list of rooms", within, |s| staged(s, "picking"));
    assert_eq!(
        flow["accounts"],
        json!([{ "account": "acct:1", "rooms": 1 }]),
        "the composer's own room alone"
    );

    ctl.run(&["type", "planning"]);
    let row = ctl.until("planning through account 2", within, |s| {
        room_of_two(&staged(s, "picking")?)
    });
    ctl.act("broadcast::Press", Some(json!({ "row": row })));
    let both = json!([
        { "account": "acct:1", "rooms": 1 },
        { "account": "acct:2", "rooms": 1 },
    ]);
    ctl.until("a room of each account", within, |s| {
        (staged(s, "picking")?["accounts"] == both).then_some(())
    });
    ctl.act("broadcast::Send", None);
    let asked = ctl.until("the question", within, |s| staged(s, "asking"));
    assert_eq!(asked["accounts"], both);
    let kept =
        timeline_in(&ctl.snapshot(), "acct:1", "general").and_then(|t| t["draft_chars"].as_u64());
    assert_eq!(kept, Some(chars), "the draft is kept until the answer");

    ctl.act("broadcast::Confirm", None);
    ctl.until("the end of the run", Duration::from_secs(60), |s| {
        let left = &s["broadcast"];
        let draft = timeline_in(s, "acct:1", "general")?["draft_chars"].as_u64()?;
        (left["flow"].is_null() && left["run"].is_null() && draft == 0).then_some(())
    });
    for (room, from) in [("general", "user:kyubi-a"), ("planning", "user:kyubi-b")] {
        let read = ctl.run(&["peer", "peer-a", "wait", room, &text, "--timeout", "60s"]);
        assert_eq!(read["from"], from, "in {room}");
    }
    assert_eq!(
        log_names_since(ctl, seen, &["broadcast."]),
        [
            "broadcast.planned",
            "broadcast.step",
            "broadcast.step",
            "broadcast.done"
        ]
    );
    a_picture_to_several_rooms(ctl, fixture);
}

/// A picture with a caption goes to rooms of two accounts from its review
/// dialog (D232), account 1's `general` having the focus. The question comes
/// first, and `peer-a` then downloads the same processed picture in each
/// room, from the right account and under the neutral name. The timeline
/// shows it, decoded in the confined process beside the app (D850).
fn a_picture_to_several_rooms(ctl: &Ctl, fixture: &Fixture) {
    let within = Duration::from_secs(30);
    let staged = |s: &Value, stage: &str| {
        let flow = &s["broadcast"]["flow"];
        (flow["stage"] == stage).then(|| flow.clone())
    };
    let photo =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../kyubi-media/tests/corpus/photo-camera.jpg");
    let given = std::fs::metadata(&photo).expect("the photo's size").len();
    let seen = last_log_seq(ctl);

    ctl.act("composer::Attach", Some(json!({ "path": photo })));
    let reviewed = ctl.until("the picture reviewed", within, |s| {
        let review = &timeline_in(s, "acct:1", "general")?["attachment"];
        if review["stage"] == "ready" {
            review["len"].as_u64()
        } else {
            None
        }
    });
    assert_ne!(reviewed, given, "the picture was processed");
    let caption = format!("a picture to several rooms {}", fixture.run_id);
    ctl.run(&["type", &caption]);
    ctl.act("attachment_review::SendToRooms", None);
    let flow = ctl.until("the list of rooms", within, |s| staged(s, "picking"));
    assert_eq!(flow["file"], true);

    ctl.run(&["type", "planning"]);
    let row = ctl.until("planning through account 2", within, |s| {
        room_of_two(&staged(s, "picking")?)
    });
    ctl.act("broadcast::Press", Some(json!({ "row": row })));
    ctl.act("broadcast::Send", None);
    let asked = ctl.until("the question", within, |s| staged(s, "asking"));
    assert_eq!(asked["file"], true);
    assert_eq!(asked["accounts"].as_array().map(Vec::len), Some(2));

    ctl.act("broadcast::Confirm", None);
    ctl.until("the end of the run", Duration::from_secs(90), |s| {
        let left = &s["broadcast"];
        let dialog = &timeline_in(s, "acct:1", "general")?["attachment"];
        (left["flow"].is_null() && left["run"].is_null() && dialog.is_null()).then_some(())
    });
    assert_eq!(status_line(ctl), "Sent to 2 rooms");
    for (room, from) in [("general", "user:kyubi-a"), ("planning", "user:kyubi-b")] {
        let read = ctl.run(&[
            "peer",
            "peer-a",
            "wait-file",
            room,
            &caption,
            "--timeout",
            "60s",
        ]);
        assert_eq!(read["from"], from, "in {room}");
        assert_eq!(read["name"], "image.jpg", "in {room}");
        assert_eq!(read["bytes"], reviewed, "what was reviewed, in {room}");
    }
    // The row draws pixels only once a decoding process answered with them.
    ctl.until("the picture shown in its room", within, |s| {
        timeline_in(s, "acct:1", "general")?["rows"]
            .as_array()?
            .iter()
            .any(|row| row["rich"]["image"] == "shown")
            .then_some(())
    });
    assert_eq!(
        log_names_since(ctl, seen, &["decoder.start_failed", "decoder.ended"]),
        Vec::<String>::new(),
        "every decoding process was confined and answered"
    );
}

/// The place of the first room of the second account in a broadcast's rows
/// that can receive.
fn room_of_two(flow: &Value) -> Option<usize> {
    let rows = flow["rows"].as_array()?;
    let second = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r["kind"] == "account")
        .nth(1)?
        .0;
    rows.iter()
        .enumerate()
        .skip(second)
        .find(|(_, r)| r["kind"] == "room" && r["barred"].is_null())
        .map(|(at, _)| at)
}

/// Pinning through `kyubi-ctl`, and an event the timeline has not loaded
/// opening in an event panel (pins module; D68). `peer-a` invites
/// `kyubi-a` to the seeded `archive`, where it may pin (level 50), and
/// sends a message there. In account 1's `archive` timeline, `timeline::ShowPinned`
/// shows the list with the message `peer-a` pinned when it seeded the
/// room, under so many later ones that the timeline has not loaded it;
/// `pins::Pin` on the peer's row pins it, and the row says `pinned` and
/// the list holds both. With
/// that entry selected, `g p` opens it in an event panel, focused, whose
/// rows hold it as their target, and the timeline panel keeps its
/// selection.
fn pins_and_the_event_panel(ctl: &Ctl, fixture: &Fixture) {
    const ACCOUNT: &str = "acct:1";
    const ROOM: &str = "archive";
    ctl.run(&["peer", "peer-a", "invite", ROOM, "kyubi-a"]);
    ctl.run(&["peer", "kyubi-a", "join", ROOM]);
    let text = format!("pin from kyubi {}", fixture.run_id);
    ctl.run(&["peer", "peer-a", "send", ROOM, &text]);
    focus_room(ctl, 1, ROOM);
    let reference = ctl.until(
        "the peer's row in the archive",
        Duration::from_secs(60),
        |s| {
            let archive = focused_timeline(s, ACCOUNT, ROOM)?;
            row(archive, &text)?["ref"].as_str().map(str::to_owned)
        },
    );
    // The peer's message is the newest row: from no selection `Prev`
    // selects the last row (NV-5), where `Next` would select the oldest
    // loaded one and have the panel page back (TL-11).
    if focused_timeline(&ctl.snapshot(), ACCOUNT, ROOM).is_some_and(|t| t["selected"].is_null()) {
        ctl.act("timeline::SelectPrevRow", None);
    }
    select_row(ctl, ACCOUNT, ROOM, &reference);

    // The list first, until it holds the seeded entry, so the pin below
    // adds to a pinned list the account has read.
    let seeded = ARCHIVE_PINNED.to_owned();
    ctl.act("timeline::ShowPinned", None);
    ctl.until("the seeded entry listed", Duration::from_secs(60), |s| {
        let entries = pinned_list(s, ACCOUNT, ROOM)?["entries"].as_array()?;
        entries
            .iter()
            .any(|e| e["text"] == ARCHIVE_PINNED)
            .then_some(())
    });

    // Pinned through the module's action, then listed beside it.
    ctl.run(&["wait", "action", "pins::Pin", "--timeout", "30s"]);
    ctl.act("pins::Pin", None);
    ctl.until("the row marked pinned", Duration::from_secs(60), |s| {
        let archive = focused_timeline(s, ACCOUNT, ROOM)?;
        (row(archive, &text)?["pinned"] == true).then_some(())
    });
    ctl.until("both pinned events listed", Duration::from_secs(60), |s| {
        let entries = pinned_list(s, ACCOUNT, ROOM)?["entries"].as_array()?;
        (entries.len() == 2
            && entries.iter().any(|e| e["text"] == text.as_str())
            && entries.iter().any(|e| e["text"] == ARCHIVE_PINNED))
        .then_some(())
    });
    let snapshot = ctl.snapshot();
    let archive = focused_timeline(&snapshot, ACCOUNT, ROOM).expect("the archive's timeline");
    assert!(
        row(archive, &seeded).is_none(),
        "the seeded pinned message is beyond the loaded rows: {archive}"
    );
    assert_eq!(archive["selected"], reference.as_str());

    // The seeded entry selected in the list, then `g p`. The list's
    // selection stops at its ends (NV-2): at the last entry it turns back.
    let mut on_seeded = false;
    let mut down = true;
    let mut last = Value::Null;
    for _ in 0..6 {
        let snapshot = ctl.snapshot();
        let list = pinned_list(&snapshot, ACCOUNT, ROOM).expect("the shown list");
        if selected_entry_text(list).as_deref() == Some(seeded.as_str()) {
            on_seeded = true;
            break;
        }
        let selected = list["selected"].clone();
        if down && !selected.is_null() && selected == last {
            down = false;
        }
        last = selected;
        let step = if down {
            "timeline::NextPinned"
        } else {
            "timeline::PrevPinned"
        };
        ctl.act(step, None);
    }
    assert!(on_seeded, "the seeded entry could not be selected");
    ctl.run(&["keys", "g p"]);
    let event = ctl.until("the event panel", Duration::from_secs(60), |s| {
        let event = model(s, "event")?;
        (event["account"] == ACCOUNT && event["state"] == "shown").then(|| event.clone())
    });
    assert_eq!(event["room_name"], ROOM, "{event}");
    assert_eq!(event["opened_from"], "pinned", "{event}");
    let target = event["target"].as_str().expect("the focused event's row");
    let rows = event["rows"].as_array().expect("the panel's rows");
    assert!(
        rows.iter()
            .any(|r| r["ref"] == target && r["text"] == seeded.as_str()),
        "the panel's target row is the seeded message: {event}"
    );
    let snapshot = ctl.snapshot();
    assert_eq!(
        focused_model(&snapshot).map(|m| m["kind"].clone()),
        Some(json!("event")),
        "the event panel has focus"
    );
    let archive = timeline_in(&snapshot, ACCOUNT, ROOM).expect("the timeline panel stays");
    assert_eq!(
        archive["selected"],
        reference.as_str(),
        "the timeline keeps its selection"
    );
    // The event panel's rows, its target selected, under the contract.
    contract_with_view(ctl, "the event panel", "event-");
}

/// The poll dialog in the automation snapshot (polls module): `polls::Create`
/// with no question opens it in account 1's `general` panel, the snapshot
/// follows the question and the answers as they are drafted, and sending
/// closes it and puts the account's own poll in the timeline, whose row's
/// accessible label GPUI's tree then holds.
fn poll_dialog(ctl: &Ctl) {
    focus_room(ctl, 1, "general");
    // The account's own poll rows: since protocol 22 a module row's text is
    // its renderer's label, and the polls module's begins "poll, " once
    // the server has echoed the start ("sending a poll" before).
    let own_rows = |s: &Value| {
        timeline_in(s, "acct:1", "general")
            .and_then(|t| t["rows"].as_array())
            .map(|rows| {
                rows.iter()
                    .filter(|r| {
                        r["own"] == true
                            && r["text"].as_str().is_some_and(|t| t.starts_with("poll, "))
                    })
                    .count()
            })
    };
    let before = own_rows(&ctl.snapshot()).unwrap_or_default();
    ctl.act("polls::Create", Some(json!({})));
    let draft = |s: &Value| {
        let poll = &timeline_in(s, "acct:1", "general")?["poll"];
        (!poll.is_null()).then(|| poll.clone())
    };
    let opened = ctl.until("the poll dialog", Duration::from_secs(30), draft);
    assert_eq!(opened["answers"], 0);
    assert_eq!(opened["max_selections"], 1);
    ctl.run(&["type", "Lunch?"]);
    ctl.until("the question", Duration::from_secs(10), |s| {
        (draft(s)?["question_chars"].as_u64()? == 6).then_some(())
    });
    for (n, answer) in [(1, "Pizza"), (2, "Soup")] {
        ctl.act("poll_dialog::Next", None);
        ctl.run(&["type", answer]);
        ctl.until("the answer written", Duration::from_secs(10), |s| {
            (draft(s)?["answers"].as_u64()? == n).then_some(())
        });
    }
    ctl.act("poll_dialog::Send", None);
    ctl.until("the dialog closed", Duration::from_secs(10), |s| {
        timeline_in(s, "acct:1", "general")?["poll"]
            .is_null()
            .then_some(())
    });
    ctl.until("the account's own poll row", Duration::from_secs(60), |s| {
        (own_rows(s)? > before).then_some(())
    });
    // The row's accessible label, read from the live window: the poll's
    // own after its sender's name.
    let label = poll_row_label(ctl, "Lunch?");
    assert!(
        !label.starts_with("poll"),
        "the label names the row's sender first: {label:?}"
    );
}

/// Waits until GPUI's accessibility tree (`kyubi-ctl a11y dump`) holds a
/// node labelled as the polls module labels the row of an open poll that
/// asks `question` (`render::label`, drawn by `module_rows::prepare_in`:
/// "sender, poll, open: question, N voted"), and returns that label. The
/// count of voters changes as the back-fill ends, so only the start is
/// matched.
fn poll_row_label(ctl: &Ctl, question: &str) -> String {
    use super::a11y;
    let wanted = format!("poll, open: {question}");
    let started = Instant::now();
    loop {
        let dump = ctl.run(&["a11y", "dump", "--unredacted"]);
        let labels: Vec<String> = a11y::nodes(&dump).map_or_else(Vec::new, |nodes| {
            nodes
                .values()
                .map(|n| a11y::label(n).to_owned())
                .filter(|l| l.contains("poll"))
                .collect()
        });
        if let Some(label) = labels.iter().find(|l| l.contains(&wanted)) {
            return label.clone();
        }
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "no node labelled {wanted:?} in GPUI's tree; labels naming a poll: {labels:?}"
        );
        pause(Duration::from_millis(250));
    }
}

/// The focused panel's model, if the focused panel is `account`'s timeline
/// of `room`.
fn focused_timeline<'a>(snapshot: &'a Value, account: &str, room: &str) -> Option<&'a Value> {
    let focus = snapshot["focus_panel"].as_u64()?;
    panels(snapshot)
        .into_iter()
        .find(|p| p["id"].as_u64() == Some(focus))
        .and_then(|p| p.get("model"))
        .filter(|m| m["kind"] == "timeline" && m["account"] == account && m["room_name"] == room)
}

/// Opens `room` through account `n` and moves focus onto its timeline: an
/// open of a room that is already open need not focus it, so the groups of
/// the centre, then of the docks, are stepped through until it has focus.
#[expect(
    clippy::panic,
    reason = "a test helper: a room that cannot be focused fails the test"
)]
fn focus_room(ctl: &Ctl, n: usize, room: &str) -> u64 {
    let account = format!("acct:{n}");
    open_room(ctl, n, room, "navigator::OpenTab");
    for step in 0..24 {
        let snapshot = ctl.snapshot();
        if focused_timeline(&snapshot, &account, room).is_some() {
            return snapshot["focus_panel"].as_u64().unwrap_or_default();
        }
        if step % 8 == 7 {
            ctl.act("tab_group::ToggleDockFocus", None);
        } else {
            ctl.act("tab_group::FocusNext", None);
        }
    }
    panic!("{account}'s {room} timeline could not be focused");
}

/// Selects the row `reference` of the focused timeline, `account`'s
/// `room`: the selection steps down to the newest row, then up, wherever
/// an earlier test left it.
fn select_row(ctl: &Ctl, account: &str, room: &str, reference: &str) {
    let mut found = false;
    let mut down = true;
    let mut last = Value::Null;
    for _ in 0..60 {
        let snapshot = ctl.snapshot();
        let selected = focused_timeline(&snapshot, account, room)
            .map_or(Value::Null, |t| t["selected"].clone());
        if selected == reference {
            found = true;
            break;
        }
        // At the newest row the selection stops moving: turn back up.
        if down && !selected.is_null() && selected == last {
            down = false;
        }
        last = selected;
        let step = if down {
            "timeline::SelectNextRow"
        } else {
            "timeline::SelectPrevRow"
        };
        ctl.act(step, None);
    }
    assert!(found, "the row {reference} could not be selected");
}

/// A Matrix link in a message opens what it names (ui-and-keyboard.md,
/// Rich text; HS-3, LA-1). `peer-a` sends in `general` a message whose HTML
/// links `planning` by its room ID. Account 1's panel shows the message,
/// and `o` on the selected row (the binding of `timeline::OpenLink`, which
/// a click on the link dispatches too) opens `planning` through account 1
/// and focuses it.
fn matrix_link(ctl: &Ctl) {
    focus_room(ctl, 1, "general");
    ctl.run(&["peer", "peer-a", "link", "general", "planning"]);
    let reference = ctl.until("the link's row", Duration::from_secs(60), |s| {
        let general = focused_timeline(s, "acct:1", "general")?;
        row(general, "see planning")?["ref"]
            .as_str()
            .map(str::to_owned)
    });
    select_row(ctl, "acct:1", "general", &reference);
    ctl.run(&["keys", "o"]);
    ctl.until(
        "planning focused through account 1",
        Duration::from_secs(30),
        |s| {
            let focus = s["focus_panel"].as_u64()?;
            panels(s)
                .into_iter()
                .find(|p| {
                    p["id"].as_u64() == Some(focus)
                        && p["model"]["kind"] == "timeline"
                        && p["model"]["account"] == "acct:1"
                        && p["model"]["room_name"] == "planning"
                })
                .map(|_| ())
        },
    );
}

/// Hint mode (ui-and-keyboard.md, Hint mode; KT-4 to KT-8, D122). In
/// account 1's `general` timeline, `secondary-j` labels the drawn tab
/// groups, rows and the other elements that can be pressed, the composer
/// among them, as the snapshot lists them by `accessibility_id`; typing
/// the label of the row `see planning` through the real keymap ends hint
/// mode and selects that row.
fn hint_mode(ctl: &Ctl) {
    let panel = focus_room(ctl, 1, "general");
    let reference = ctl.until("general's link row", Duration::from_secs(30), |s| {
        let general = focused_timeline(s, "acct:1", "general")?;
        Some(row(general, "see planning")?["ref"].as_str()?.to_owned())
    });
    ctl.run(&["keys", "secondary-j"]);
    let hints = ctl.until("the hint labels", Duration::from_secs(10), |s| {
        let hints = s["hints"].as_array()?;
        (!hints.is_empty()).then(|| hints.clone())
    });
    let labelled = |wanted: &str| hints.iter().any(|h| h["target"] == wanted);
    assert!(
        hints.iter().any(|h| h["target"]
            .as_str()
            .is_some_and(|t| t.starts_with("kyubi.group."))),
        "a tab group is labelled"
    );
    assert!(
        labelled(&format!("kyubi.panel.timeline.{panel}.composer")),
        "the composer is labelled"
    );
    let key = reference
        .strip_prefix("msg:")
        .expect("a row's reference is msg:<key>");
    let wanted = format!("kyubi.panel.timeline.{panel}.row.{key}");
    let label = hints
        .iter()
        .find(|h| h["target"] == wanted.as_str())
        .and_then(|h| h["label"].as_str())
        .expect("the row is labelled")
        .to_owned();
    let lengths: Vec<usize> = hints
        .iter()
        .filter_map(|h| h["label"].as_str().map(|l| l.chars().count()))
        .collect();
    assert!(
        lengths.iter().all(|&n| n == label.chars().count()),
        "every label has one length (KT-4)"
    );
    let keys: Vec<String> = label.chars().map(String::from).collect();
    ctl.run(&["keys", &keys.join(" ")]);
    ctl.until("the row selected", Duration::from_secs(10), |s| {
        let hints_gone = s["hints"].as_array().is_none_or(Vec::is_empty);
        let general = focused_timeline(s, "acct:1", "general")?;
        (hints_gone && general["selected"] == reference.as_str()).then_some(())
    });
}

/// The live-region announcer (ui-and-keyboard.md, Accessibility; AN-1 to
/// AN-8). With account 1's `general` focused, a message `peer-a` sends
/// there is announced politely, as the snapshot and, on Windows, the OS
/// tree's `Status` node `kyubi.announcer` say.
fn announcer(ctl: &Ctl, fixture: &Fixture) {
    focus_room(ctl, 1, "general");
    let text = format!("announce me {}", fixture.run_id);
    ctl.run(&["peer", "peer-a", "send", "general", &text]);
    ctl.until("the announcement", Duration::from_secs(60), |s| {
        s["announcement"]
            .as_str()?
            .starts_with("New message from")
            .then_some(())
    });
    if cfg!(windows) {
        assert_eq!(
            a11y_count(ctl, "kyubi.announcer", |n| n == 1),
            1,
            "one live region"
        );
        let found = ctl.run(&["a11y", "find", "kyubi.announcer"]);
        assert!(
            found["elements"][0]["name"]
                .as_str()
                .is_some_and(|name| !name.is_empty()),
            "the live region has its text: {found}"
        );
    }
}

/// The threads module through the real window (features-and-mscs.md,
/// Threads): in account 1's timeline, select the peer's message, open its
/// thread with `threads::Open`, see the thread panel bound to the same
/// account with the message as its root, reply in it through its own
/// composer, close it again, see the root's row in the room timeline
/// carry the thread with its reply count, and list the room's threads
/// beside its messages and in a panel of their own.
fn thread_panel(ctl: &Ctl, root: &str) {
    // Account 1's composer has focus, from its last send.
    ctl.act("composer::Leave", None);
    let mut selected = false;
    for _ in 0..30 {
        let snapshot = ctl.snapshot();
        if let Some(a) = timeline_of(&snapshot, "acct:1")
            && let Some(r) = row(a, root)
            && a["selected"] == r["ref"]
        {
            selected = true;
            break;
        }
        ctl.act("timeline::SelectPrevRow", None);
    }
    assert!(selected, "the peer's message could not be selected");
    ctl.act("threads::Open", None);
    let thread = ctl.until("the thread panel", Duration::from_secs(30), |s| {
        let t = model(s, "thread")?;
        (t["account"] == "acct:1" && t["rows"].as_array()?.iter().any(|r| r["text"] == root))
            .then(|| t.clone())
    });
    assert_eq!(thread["account_label"], "Account 1");
    assert_eq!(thread["draft_chars"], 0);
    // Reply in the thread through its own composer.
    let answer = format!("in the thread, {root}");
    ctl.act("threads::ReplyInThread", None);
    ctl.run(&["type", &answer]);
    let chars = answer.chars().count() as u64;
    ctl.until("the thread's draft", Duration::from_secs(10), |s| {
        (model(s, "thread")?["draft_chars"].as_u64()? == chars).then_some(())
    });
    ctl.act("composer::Send", None);
    ctl.until("the reply in the thread", Duration::from_secs(30), |s| {
        let rows = model(s, "thread")?["rows"].as_array()?.clone();
        rows.iter()
            .any(|r| r["text"] == answer.as_str())
            .then_some(())
    });
    contract_with_view(ctl, "the thread panel", "thread-row-");
    ctl.act("threads::Close", None);
    ctl.until("the thread panel closed", Duration::from_secs(10), |s| {
        model(s, "thread").is_none().then_some(())
    });
    // The root's row in the room timeline now shows its thread: a root
    // with at least the one reply.
    let thread = ctl.until("the root's reply count", Duration::from_secs(30), |s| {
        let a = timeline_of(s, "acct:1")?;
        let t = row(a, root)?["thread"].clone();
        (t["role"] == "root" && t["replies"].as_u64()? >= 1).then_some(t)
    });
    assert!(
        thread["thread"]
            .as_str()
            .is_some_and(|t| t.starts_with("thread:"))
    );

    // The room's threads at the side of its messages, with the keys, and
    // hidden again (D610).
    let listed = |s: &Value| timeline_of(s, "acct:1").map(|a| a["threads"].clone());
    ctl.act("threads::FocusList", None);
    ctl.until("the threads in the room", Duration::from_secs(30), |s| {
        (!listed(s)?["entries"].as_array()?.is_empty()).then_some(())
    });
    contract_with_view(ctl, "the threads in the room", "thread-entry-");
    ctl.act("threads::ToggleList", None);
    ctl.until("the room without them", Duration::from_secs(10), |s| {
        listed(s)?.is_null().then_some(())
    });

    // The room's thread list, with the thread in it, under the contract;
    // then account 1's timeline is focused again.
    let back = timeline_panel(&ctl.snapshot(), "acct:1").expect("account 1's timeline");
    ctl.act("threads::OpenList", None);
    ctl.until("the thread list", Duration::from_secs(30), |s| {
        let list = model(s, "thread_list")?;
        (!list["entries"].as_array()?.is_empty()).then_some(())
    });
    contract_with_view(ctl, "the thread list", "thread-entry-");
    let list = model_panel(&ctl.snapshot(), "thread_list").expect("the thread list panel");
    ctl.act("tab_group::ActivatePanel", Some(json!({ "panel": list })));
    ctl.act("tab_group::Close", None);
    ctl.until("the thread list closed", Duration::from_secs(10), |s| {
        model(s, "thread_list").is_none().then_some(())
    });
    ctl.act("tab_group::ActivatePanel", Some(json!({ "panel": back })));
}

/// The space browser's model.
fn browser(snapshot: &Value) -> Option<&Value> {
    model(snapshot, "space_browser")
}

/// The name of the space browser's selected child.
fn selected_name(browser: &Value) -> Option<String> {
    browser["entries"]
        .as_array()?
        .iter()
        .find(|e| e["selected"] == true)
        .and_then(|e| e["name"].as_str())
        .map(str::to_owned)
}

/// The spaces module through the real window (features-and-mscs.md,
/// Spaces): from the navigator's `team` tab through account 1,
/// `spaces::OpenBrowser` opens the space browser, which pages the space
/// through that account and lists `planning`, joined, and the seeded
/// `lobby`, not joined. `spaces::Preview` shows `lobby`'s summary from
/// the server; the real keymap's `shift-enter` asks to join it through
/// the panel's account and `y` joins it. `spaces::Leave` lists the space
/// and the rooms under it the account joined; choosing `lobby` and
/// confirming leaves `team` and `lobby` and keeps `planning`, which the
/// navigator then lists outside any space.
fn space_browser(ctl: &Ctl) {
    ctl.act("workspace::OpenNavigator", None);
    ctl.act("navigator::BrowseAccount", Some(json!({ "account": 1 })));
    // Past the tab of direct messages.
    ctl.act("navigator::NextTab", None);
    ctl.act("navigator::NextTab", None);
    ctl.until("the team tab", Duration::from_secs(30), |s| {
        let nav = model(s, "navigator")?;
        (nav["tabs"][2]["selected"] == true).then_some(())
    });
    ctl.act("spaces::OpenBrowser", None);
    let opened = ctl.until("the space browser's rooms", Duration::from_secs(60), |s| {
        let b = browser(s)?;
        let names: Vec<&str> = b["entries"]
            .as_array()?
            .iter()
            .filter_map(|e| e["name"].as_str())
            .collect();
        (names.contains(&"planning") && names.contains(&"lobby")).then(|| b.clone())
    });
    assert_eq!(opened["account"], "acct:1");
    assert_eq!(opened["space_name"], "team");
    let entry = |name: &str| {
        opened["entries"]
            .as_array()
            .and_then(|e| e.iter().find(|e| e["name"] == name))
            .cloned()
            .unwrap_or(Value::Null)
    };
    assert_eq!(entry("planning")["membership"], "joined");
    assert_eq!(entry("lobby")["membership"], "none");
    assert_eq!(entry("lobby")["join_rule"], "public");

    nested_row(ctl);
    offer_and_picker(ctl);

    // Select the lobby.
    select_child(ctl, "lobby");

    // Its summary, through the panel's account.
    ctl.act("spaces::Preview", None);
    let summary = ctl.until("the lobby's summary", Duration::from_secs(30), |s| {
        let p = browser(s)?.get("preview")?.clone();
        (p["state"] != "loading").then_some(p)
    });
    assert_eq!(summary["state"], "shown", "{summary}");
    assert_eq!(summary["name"], "lobby");
    assert_eq!(summary["join_rule"], "public");
    assert_eq!(summary["membership"], "none");
    ctl.act("spaces::ClosePreview", None);

    // Join it through the real keymap: the question, then `y`.
    ctl.run(&["keys", "shift-enter"]);
    ctl.until("the join question", Duration::from_secs(10), |s| {
        browser(s)?["confirm"].as_str().map(|_| ())
    });
    ctl.run(&["keys", "y"]);
    ctl.until("the lobby joined", Duration::from_secs(60), |s| {
        let b = browser(s)?;
        let lobby = b["entries"]
            .as_array()?
            .iter()
            .find(|e| e["name"] == "lobby")?;
        (lobby["membership"] == "joined").then_some(())
    });

    contract_with_view(ctl, "the space browser", "sbentry-");

    // Leave the space with the lobby, keeping planning.
    ctl.act("spaces::Leave", None);
    let question = ctl.until("the leave question", Duration::from_secs(30), |s| {
        let l = browser(s)?.get("leave")?.clone();
        (l["loading"] == false).then_some(l)
    });
    contract_with_view(ctl, "the leave question", "sbleave-");
    let rooms = question["rooms"].as_array().expect("the rooms to leave");
    let names: Vec<&str> = rooms.iter().filter_map(|r| r["name"].as_str()).collect();
    assert!(
        names.contains(&"planning") && names.contains(&"lobby"),
        "{question}"
    );
    assert_eq!(names.last(), Some(&"team"), "the space last");
    let chosen: Vec<&str> = rooms
        .iter()
        .filter(|r| r["chosen"] == true)
        .filter_map(|r| r["name"].as_str())
        .collect();
    assert_eq!(chosen, ["team"], "only the space at first");
    for _ in 0..rooms.len() {
        let snapshot = ctl.snapshot();
        let selected = browser(&snapshot)
            .and_then(|b| b["leave"]["rooms"].as_array().cloned())
            .and_then(|r| r.into_iter().find(|r| r["selected"] == true));
        if selected.is_some_and(|r| r["name"] == "lobby") {
            break;
        }
        ctl.act("spaces::SelectNext", None);
    }
    ctl.act("spaces::ToggleLeaveRoom", None);
    ctl.act("spaces::ConfirmLeave", None);
    // The navigator no longer has the team tab, and lists planning
    // outside any space.
    ctl.act("workspace::OpenNavigator", None);
    ctl.until(
        "team left and planning kept",
        Duration::from_secs(60),
        |s| {
            let nav = model(s, "navigator")?;
            let tabs = nav["tabs"].as_array()?;
            let names = entry_names(s, "acct:1")?;
            (tabs.len() == 2
                && names.iter().any(|n| n == "planning")
                && !names.iter().any(|n| n == "lobby"))
            .then_some(())
        },
    );
}

/// Selects the space browser's child `name`: the selection steps down to
/// the last row, then up, wherever an earlier step left it.
fn select_child(ctl: &Ctl, name: &str) {
    let mut found = false;
    let mut down = true;
    let mut last = None;
    for _ in 0..30 {
        let selected = selected_name(browser(&ctl.snapshot()).unwrap_or(&Value::Null));
        if selected.as_deref() == Some(name) {
            found = true;
            break;
        }
        // At the last row the selection stops moving: turn back up.
        if down && selected.is_some() && selected == last {
            down = false;
        }
        last = selected;
        ctl.act(
            if down {
                "spaces::SelectNext"
            } else {
                "spaces::SelectPrev"
            },
            None,
        );
    }
    assert!(found, "{name} could not be selected in the space browser");
}

/// The space browser's row of `name`, if it lists one.
fn browser_entry(snapshot: &Value, name: &str) -> Option<Value> {
    browser(snapshot)?["entries"]
        .as_array()?
        .iter()
        .find(|e| e["name"] == name)
        .cloned()
}

/// A subspace shown in place (`spaces::Expand`, `right`; the spaces item's
/// T1b check of a nested row): `team` lists the seeded public subspace
/// `projects`, which no kyubi user has joined. Expanding it pages it
/// through the panel's account, and its room `roadmap` is listed under it,
/// one level deeper, with `projects` marked expanded; `left`
/// (`spaces::Collapse`) on `projects` hides `roadmap` again.
fn nested_row(ctl: &Ctl) {
    let projects = ctl.until("team lists projects", Duration::from_secs(60), |s| {
        browser_entry(s, "projects")
    });
    assert_eq!(projects["kind"], "space");
    assert_eq!(projects["membership"], "none");
    assert_eq!(projects["depth"], 0);
    assert_eq!(projects["expanded"], false);
    select_child(ctl, "projects");
    ctl.run(&["keys", "right"]);
    let roadmap = ctl.until("roadmap under projects", Duration::from_secs(60), |s| {
        let projects = browser_entry(s, "projects")?;
        let roadmap = browser_entry(s, "roadmap")?;
        (projects["expanded"] == true).then_some(roadmap)
    });
    assert_eq!(roadmap["depth"], 1, "{roadmap}");
    assert_eq!(roadmap["kind"], "room");
    assert_eq!(roadmap["membership"], "none");
    // Listed right under its subspace.
    let names: Vec<String> = browser(&ctl.snapshot())
        .and_then(|b| b["entries"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|e| e["name"].as_str().map(str::to_owned))
        .collect();
    let at = names.iter().position(|n| n == "projects");
    assert_eq!(
        at.and_then(|i| names.get(i + 1)).map(String::as_str),
        Some("roadmap"),
        "{names:?}"
    );
    select_child(ctl, "projects");
    ctl.run(&["keys", "left"]);
    ctl.until("projects collapsed", Duration::from_secs(30), |s| {
        let projects = browser_entry(s, "projects")?;
        (projects["expanded"] == false && browser_entry(s, "roadmap").is_none()).then_some(())
    });
}

/// The browser's waiting edit (`spaces::AddChild`, `RemoveChild`), once
/// the accounts have answered.
fn edit_answered(snapshot: &Value) -> Option<Value> {
    let edit = browser(snapshot)?.get("edit")?.clone();
    (edit.is_object() && edit["loading"] == false).then_some(edit)
}

/// The offer and the room picker (`spaces::AddChild`, `c`, and
/// `spaces::RemoveChild`, `shift-d`; D63): the browser browses `team` as
/// account 1, but only `kyubi-b`, at level 50 there as seeded, may change
/// its rooms, so the core offers account 2 alone. `enter` opens the room
/// picker over account 2's joined rooms; typing `vault` and `enter` adds
/// that room through account 2, and the browser, listing again from its
/// first page, shows it. Removing it offers account 2 alone again, and `y`
/// removes it, so the rest of the run sees `team` as seeded. Nothing here
/// reads the child's `m.space.parent` (Q146), and the parent option of
/// RL-21 and RL-22 is not asked (Q285).
fn offer_and_picker(ctl: &Ctl) {
    ctl.run(&["keys", "c"]);
    let edit = ctl.until("the offer to add", Duration::from_secs(30), edit_answered);
    assert_eq!(edit["kind"], "add");
    assert_eq!(edit["offered"], json!(["acct:2"]), "{edit}");
    assert_eq!(edit["account"], "acct:2");
    assert_eq!(edit["picking"], false);
    ctl.run(&["keys", "enter"]);
    ctl.until("the room picker", Duration::from_secs(30), |s| {
        (browser(s)?["edit"]["picking"] == true).then_some(())
    });
    ctl.run(&["type", "vault"]);
    // The picker reorders as the query is typed; let it settle first.
    ctl.run(&["wait", "idle"]);
    ctl.run(&["keys", "enter"]);
    let vault = ctl.until("vault added to team", Duration::from_secs(60), |s| {
        let b = browser(s)?;
        (b["edit"].is_null()).then_some(())?;
        browser_entry(s, "vault")
    });
    assert_eq!(vault["depth"], 0);
    assert_eq!(vault["membership"], "joined", "account 1 joined vault");

    select_child(ctl, "vault");
    ctl.run(&["keys", "shift-d"]);
    let edit = ctl.until(
        "the offer to remove",
        Duration::from_secs(30),
        edit_answered,
    );
    assert_eq!(edit["kind"], "remove");
    assert_eq!(edit["offered"], json!(["acct:2"]), "{edit}");
    assert_eq!(edit["account"], "acct:2");
    let seen = last_log_seq(ctl);
    ctl.run(&["keys", "y"]);
    // On a timeout the snapshot cannot say whether the removal failed or
    // the reload after it listed `vault` again (TODO.md, the item on the
    // two-account test failing on Windows at this step); the log
    // outline's names since the press can: a reload follows only a
    // removal that succeeded.
    let started = Instant::now();
    loop {
        let snapshot = ctl.snapshot();
        let removed = browser(&snapshot).is_some_and(|b| {
            b["edit"].is_null()
                && browser_entry(&snapshot, "vault").is_none()
                && browser_entry(&snapshot, "planning").is_some()
        });
        if removed {
            break;
        }
        // The message, and the log read in it, only on a failure.
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "timed out waiting for vault removed from team; the log's space and hierarchy \
             events since the press: {:?}; last snapshot: {snapshot}",
            log_names_since(ctl, seen, &["account.space_", "account.hierarchy_"])
        );
        pause(Duration::from_millis(250));
    }
}

/// The names of the log outline's records after record `seen` whose names
/// start with one of `prefixes`, in order; names alone (D22).
fn log_names_since(ctl: &Ctl, seen: u64, prefixes: &[&str]) -> Vec<String> {
    let since = seen.to_string();
    let logs = ctl.run(&["logs", "--since", &since]);
    logs["records"].as_array().map_or_default(|records| {
        records
            .iter()
            .filter(|r| r["seq"].as_u64().is_some_and(|q| q > seen))
            .filter_map(|r| r["name"].as_str())
            .filter(|n| prefixes.iter().any(|p| n.starts_with(p)))
            .map(str::to_owned)
            .collect()
    })
}

/// A space left from another client moves the navigator to the pinned tab
/// (TODO.md, "The navigator's lists from the core"; RL-16). With account 2
/// browsed on its `team` tab, `kyubi-b` leaves `team` from another device
/// (`kyubi-ctl peer kyubi-b leave team`); once account 2's sync brings the
/// leave, the navigator browses the tab of rooms outside spaces, one of the
/// two pinned ones left, which lists `planning`, still joined.
fn space_left_elsewhere(ctl: &Ctl) {
    ctl.act("workspace::OpenNavigator", None);
    ctl.act("navigator::BrowseAccount", Some(json!({ "account": 2 })));
    ctl.until("account 2's team tab", Duration::from_secs(30), |s| {
        let nav = model(s, "navigator")?;
        let tabs = nav["tabs"].as_array()?;
        (nav["account"] == "acct:2" && tabs.len() == 3 && tabs[2]["name"] == "team").then_some(())
    });
    // Past the tab of direct messages.
    ctl.act("navigator::NextTab", None);
    ctl.act("navigator::NextTab", None);
    ctl.until("account 2 on its team tab", Duration::from_secs(30), |s| {
        let nav = model(s, "navigator")?;
        (nav["account"] == "acct:2" && nav["tabs"][2]["selected"] == true).then_some(())
    });
    let left = ctl.run(&["peer", "kyubi-b", "leave", "team"]);
    assert_eq!(left["left"], true, "{left}");
    ctl.until(
        "the pinned tab after team was left elsewhere",
        Duration::from_secs(60),
        |s| {
            let nav = model(s, "navigator")?;
            let tabs = nav["tabs"].as_array()?;
            let names = entry_names(s, "acct:2")?;
            (tabs.len() == 2
                && tabs[0]["ref"] == "tab:outside"
                && tabs[0]["selected"] == true
                && names.iter().any(|n| n == "planning"))
            .then_some(())
        },
    );
}

/// The automation item's "Done when" (TODO.md, testing-and-automation.md,
/// Subcommands): a dev build launched against the harness, a room opened, a
/// message sent and read back, with `kyubi-ctl` alone, through the
/// subcommands M6 added. Every response that came from the app carries
/// `revision` and `frame`. Its peer is `peer-b`, which no other test uses,
/// and its name sorts it after the key-pool test: the gui tier runs one
/// test at a time in name order. It logs `kyubi-b` in, as the key-pool test
/// does, and both send encrypted: the seeder gives `kyubi-b` its
/// cross-signing identity and a recovery key, and each instance's
/// `fixture login` recovers with it, so neither depends on being the first
/// instance (before 2026-12-07 the first one bootstrapped the identity and
/// a later one could not send encrypted; TODO.md). The `gui-order` tier
/// runs this test first and then the key-pool test alone, against one
/// server, for the other order.
#[test]
#[ignore = "needs the T1b homeserver and the automation build; run it through `just e2e`"]
fn with_kyubi_ctl_alone_a_room_is_opened_and_a_message_read_back() {
    let fixture = fixture();
    let mut ctl = Ctl::new(&fixture);
    ctl.instance = format!("gui-ctl-{}", fixture.run_id);
    let window = window_mode();
    let launched = ctl.run(&["launch", "--window", &window, "--timeout", "120"]);
    ctl.root = launched["data_root"].as_str().map(PathBuf::from);

    // `fixture load` checks the seeded scenario and names it by aliases.
    let load = ctl.run(&["fixture", "load", "default"]);
    let rooms: Vec<&str> = load["rooms"]
        .as_array()
        .expect("the scenario's rooms")
        .iter()
        .filter_map(|r| r["ref"].as_str())
        .collect();
    assert!(rooms.contains(&"room:general"), "{load}");
    let idle = ctl.run(&["wait", "idle"]);
    assert!(
        idle["revision"].is_u64() && idle["frame"].is_u64(),
        "{idle}"
    );

    // `actions`: names, documentation, argument schemas and availability.
    let filtered = ctl.run(&["actions", "--filter", "navigator::"]);
    let names: Vec<&str> = filtered["actions"]
        .as_array()
        .expect("actions")
        .iter()
        .filter_map(|a| a["name"].as_str())
        .collect();
    assert!(names.contains(&"navigator::Open"), "{filtered}");
    assert!(
        names.iter().all(|n| n.contains("navigator::")),
        "{filtered}"
    );
    let login = ctl.run(&["actions", "account_manager::AddPassword"]);
    assert!(login["action"]["schema"].is_object(), "{login}");
    let available = ctl.run(&["actions", "--available"]);
    let available = available["actions"].as_array().expect("actions");
    assert!(available.len() > 1, "the workspace's actions at least");
    assert!(available.iter().all(|a| a["available"] == true));
    assert!(
        available
            .iter()
            .any(|a| a["name"] == "workspace::OpenNavigator"),
        "the workspace's actions are available from its focus"
    );

    // A login, waited for by state; the room opened through the navigator.
    let b = ctl.run(&["fixture", "login", "kyubi-b", "--timeout", "90s"]);
    assert_eq!(b["account"], "acct:1");
    assert_eq!(b["recovery"], "recovered", "{b}");
    ctl.run(&["wait", "account", "acct:1", "syncing", "--timeout", "60s"]);
    open_room(&ctl, 1, "general", "navigator::OpenTab");
    let snapshot = ctl.snapshot();
    let panel = timeline_panel(&snapshot, "acct:1").expect("the timeline panel");
    let panel_ref = format!("panel:timeline#{panel}");
    ctl.run(&["wait", "focus", &panel_ref]);

    // Sent through the composer and read back from the timeline's model.
    let text = format!("ctl says hi {}", fixture.run_id);
    send_in(&ctl, "acct:1", "general", &text);
    let waited = ctl.run(&["wait", "text", &text, "--timeout", "60s"]);
    assert_eq!(waited["matched"], true);
    let model = ctl.run(&["snapshot", "--panel", &panel_ref, "--unredacted"]);
    let rows = model["panel"]["model"]["rows"].as_array().expect("rows");
    assert!(
        rows.iter()
            .any(|r| r["text"] == text.as_str() && r["own"] == true),
        "{model}"
    );
    let found = ctl.run(&["find", &text, "--unredacted"]);
    assert!(
        !found["matches"].as_array().expect("matches").is_empty(),
        "{found}"
    );

    // A peer answers; its device and keys stay in the peer store between
    // calls, and it reacts to kyubi's message.
    let reply = format!("peer answers {}", fixture.run_id);
    ctl.run(&["peer", "peer-b", "send", "general", &reply]);
    ctl.run(&["wait", "text", &reply, "--timeout", "60s"]);
    let store = ctl
        .root
        .as_ref()
        .expect("the root")
        .join("peers")
        .join("peer-b");
    assert!(store.is_dir(), "the peer store is in the instance root");
    ctl.run(&["peer", "peer-b", "react", "general", &text, "--key", "+1"]);
    ctl.run(&["peer", "peer-b", "wait", "general", &text]);

    // The snapshot's parts and its narrowing.
    let aria = ctl.run(&[
        "snapshot", "--format", "aria", "--root", &panel_ref, "--depth", "1",
    ]);
    let lines: Vec<&str> = aria["aria"].as_str().expect("aria text").lines().collect();
    assert!(lines[0].contains(&format!("[ref={panel_ref}]")), "{aria}");
    assert!(
        lines
            .iter()
            .all(|l| l.starts_with("- ") || l.starts_with("  - "))
    );
    let layout = ctl.run(&["snapshot", "--only", "layout"]);
    assert!(layout["regions"].is_array(), "{layout}");
    assert!(!layout.to_string().contains("\"rows\""), "no view models");
    let focus = ctl.run(&["snapshot", "--only", "focus"]);
    assert_eq!(focus["focused_panel"], panel_ref.as_str(), "{focus}");

    // `do --panel` dispatches along that panel's path, and refuses an
    // action that path does not handle. Focus is inside the panel, so an
    // action the focused element's path lacks is one the panel's lacks.
    let done = ctl.run(&["do", "--panel", &panel_ref, "timeline::FocusComposer"]);
    assert_eq!(done["dispatched"], true);
    let all = ctl.run(&["actions"]);
    let unavailable = all["actions"]
        .as_array()
        .expect("actions")
        .iter()
        .find(|a| a["available"] == false && a["schema"].is_null())
        .and_then(|a| a["name"].as_str())
        .expect("an action without arguments that the focused path lacks")
        .to_owned();
    let (code, refused) = ctl
        .try_run(&["do", "--panel", &panel_ref, &unavailable])
        .expect_err("an action the panel's path lacks is refused");
    assert_eq!(code, 1, "{refused}");
    assert_eq!(refused["error"]["kind"], "NotAvailable", "{refused}");

    // `keys` through the real keymap, `wait revision` and `wait gone`.
    ctl.run(&["keys", "escape"]);
    let revision = ctl.run(&["wait", "idle"])["revision"]
        .as_u64()
        .expect("a revision");
    ctl.run(&["wait", "revision", &revision.to_string()]);
    ctl.run(&["wait", "gone", "text that no view shows", "--timeout", "5s"]);
    ctl.run(&["wait", "layout", "panel:timeline"]);
    ctl.run(&["wait", "action", "workspace::OpenNavigator"]);

    if SCREENSHOTS {
        let shot = ctl.run(&["screenshot"]);
        assert!(shot["width"].as_u64().unwrap_or(0) > 0, "{shot}");
        let _removed = std::fs::remove_file(shot["path"].as_str().unwrap_or_default());
    } else {
        println!("screenshot here: {:?}", ctl.try_run(&["screenshot"]));
    }
    let logs = ctl.run(&["logs"]);
    assert!(logs["records"].is_array());

    // An encrypted send from this instance of `kyubi-b`, which is not the
    // first to log `kyubi-b` in when the key-pool test ran before it:
    // `fixture login` recovered its device with the seeded key, so the
    // identity signed it and `IdentityBasedStrategy` lets it encrypt
    // (TODO.md, a T1b instance of a seeded user after the first).
    ctl.run(&["peer", "peer-b", "invite", "cellar", "kyubi-b"]);
    ctl.run(&["peer", "kyubi-b", "join", "cellar"]);
    open_room(&ctl, 1, "cellar", "navigator::OpenTab");

    ctl.until("the cellar's timeline", Duration::from_secs(60), |s| {
        timeline_in(s, "acct:1", "cellar").map(|_| ())
    });
    let sealed = format!("ctl seals {}", fixture.run_id);
    send_in(&ctl, "acct:1", "cellar", &sealed);
    ctl.until("the encrypted message sent", Duration::from_secs(60), |s| {
        let cellar = timeline_in(s, "acct:1", "cellar")?;
        matches!(
            row(cellar, &sealed)?["state"].as_str(),
            Some("sent" | "remote")
        )
        .then_some(())
    });
}

/// The rest of what ran by hand on 2026-12-03 on the `empty` fixture: `do`
/// with and without settling, `snapshot --format aria`, `fixture reset`, and
/// a replay of the session's recording against the reset instance.
#[test]
#[ignore = "needs the automation build and a desktop; run it through `just e2e`"]
fn with_a_reset_instance_a_recorded_session_replays() {
    let fixture = fixture();
    let mut ctl = Ctl::new(&fixture);
    ctl.instance = format!("gui-replay-{}", fixture.run_id);
    ctl.fixture = "empty";
    let window = window_mode();
    let launched = ctl.run(&["launch", "--window", &window, "--timeout", "120"]);
    ctl.root = launched["data_root"].as_str().map(PathBuf::from);
    let started_at = launched["started_at"].as_u64().expect("started_at");

    // The navigator, focused at first, does not split (D94).
    ctl.run(&["do", "workspace::OpenSettings"]);
    ctl.run(&["do", "tab_group::SplitRight"]);
    ctl.run(&["do", "tab_group::FocusLeft", "--no-settle"]);
    ctl.run(&["wait", "idle"]);
    ctl.run(&["snapshot", "--format", "aria"]);
    ctl.run(&["snapshot", "--only", "layout"]);

    let root_name = ctl
        .root
        .as_ref()
        .and_then(|r| r.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .expect("the root's name");
    let target = ctl
        .exe
        .parent()
        .and_then(Path::parent)
        .expect("kyubi-ctl is in <target>/debug")
        .to_path_buf();
    let recording = target
        .join("kyubi-ctl")
        .join("sessions")
        .join(format!("{root_name}-{started_at}.jsonl"));
    assert!(recording.is_file(), "{}", recording.display());

    ctl.run(&["fixture", "reset", "--timeout", "120s"]);
    let replayed = ctl.run(&["replay", &recording.display().to_string(), "--stop-on-diff"]);
    assert_eq!(replayed["matched"], true, "{replayed}");
    let _removed = std::fs::remove_file(&recording);
}

/// A window that hangs leaves a report that names the function it was in
/// (D1160): `stall` blocks the app's main thread for longer than a freeze
/// takes to count as one, and `kyubi reports` prints what was written. A
/// session started without `--reports` writes none.
#[test]
#[ignore = "needs the automation build and a desktop; run it through `just e2e`"]
fn a_frozen_window_leaves_a_report_that_says_where_it_was() {
    let fixture = fixture();
    let mut ctl = Ctl::new(&fixture);
    ctl.instance = format!("gui-freeze-{}", fixture.run_id);
    ctl.fixture = "empty";
    let window = window_mode();
    for reports in [false, true] {
        let mut launch = vec!["launch", "--window", &window, "--timeout", "120"];
        if reports {
            launch.push("--reports");
        }
        let launched = ctl.run(&launch);
        let root = launched["data_root"].as_str().map(PathBuf::from);
        let root = root.expect("the session's root");
        ctl.root = Some(root.clone());
        ctl.run(&["wait", "idle"]);
        ctl.run(&["stall", "8s"]);
        if !reports {
            let printed = report_of(&ctl, &root);
            assert_eq!(printed, None, "nothing is written unless it is wanted");
            continue;
        }
        // The file is there before the functions have their names, and is
        // renamed once the user was told of it, so a look may come too early
        // or find nothing under the name it saw.
        let started = Instant::now();
        let mut printed = None;
        while started.elapsed() < Duration::from_secs(20) {
            printed = report_of(&ctl, &root);
            if printed.iter().any(|p| p.contains("stall_on_purpose")) {
                break;
            }
            pause(Duration::from_millis(200));
        }
        let printed = printed.expect("a report");
        assert!(printed.contains("stall_on_purpose"), "{printed}");
    }
}

/// The newest report in `root`, as `kyubi reports` prints it just now.
fn report_of(ctl: &Ctl, root: &Path) -> Option<String> {
    let folder = std::fs::read_dir(root.join("cache").join("reports")).ok()?;
    let names = folder
        .flatten()
        .map(|f| f.file_name().to_string_lossy().into_owned());
    let name = names.max()?;
    // kyubi-ctl is in <target>/debug, and what it starts in
    // <target>/kyubi-ctl/bin/dev.
    let built = ctl.exe.with_file_name("../kyubi-ctl/bin/dev");
    let out = Command::new(built.join(format!("kyubi{}", std::env::consts::EXE_SUFFIX)))
        .args(["reports", &name, "--data-root"])
        .arg(root)
        .output()
        .expect("kyubi prints the report");
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// A seeded user's devices as `GET /devices` lists them, read by a session
/// of the user's own that sends no device name and never syncs.
struct DeviceReader {
    rt: tokio::runtime::Runtime,
    peer: Peer,
}

impl DeviceReader {
    fn login(fixture: &Fixture, role: &str) -> Self {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime for the reading session");
        let user = &fixture.users[role];
        let peer = rt
            .block_on(Peer::login(
                &fixture.homeserver,
                &user.localpart,
                &user.password,
                None,
            ))
            .expect("the reading session logs in");
        Self { rt, peer }
    }

    /// Every device of the user but the reader's own, by ID, with its
    /// display name.
    fn devices(&self) -> BTreeMap<String, Option<String>> {
        let own = self.peer.client().device_id().expect("the reader's device");
        self.rt
            .block_on(self.peer.client().devices())
            .expect("GET /devices answers")
            .devices
            .into_iter()
            .filter(|d| d.device_id != own)
            .map(|d| (d.device_id.to_string(), d.display_name))
            .collect()
    }

    /// Logs out, which deletes the reader's device.
    fn logout(self) {
        self.rt
            .block_on(self.peer.logout())
            .expect("the reading session logs out");
    }
}

/// The rename dialog of the open account manager, while it is open.
fn rename_dialog(snapshot: &Value) -> Option<&Value> {
    model(snapshot, "account_manager")?
        .get("rename")
        .filter(|r| !r.is_null())
}

/// The state of account `account` in the snapshot.
fn account_state(snapshot: &Value, account: &str) -> Option<String> {
    snapshot["accounts"]
        .as_array()?
        .iter()
        .find(|a| a["ref"] == account)?["state"]
        .as_str()
        .map(str::to_owned)
}

/// Every path under `root`, outside the peers' stores, whose name holds
/// `needle`.
fn names_holding(root: &Path, needle: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut todo = vec![root.to_path_buf()];
    while let Some(dir) = todo.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if dir == root && name == "peers" {
                continue;
            }
            if name.contains(needle) {
                found.push(path.clone());
            }
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                todo.push(path);
            }
        }
    }
    found
}

/// Opens the account manager's rename dialog for account 1 and goes on past
/// the warning, checking on the way that the warning takes no name.
fn open_rename_field(ctl: &Ctl) {
    ctl.act("workspace::OpenAccountManager", None);
    ctl.act("account_manager::Select", Some(json!({ "account": 1 })));
    ctl.act("account_manager::RenameDevice", None);
    let dialog = ctl.until("the rename warning", Duration::from_secs(10), |s| {
        rename_dialog(s)
            .filter(|r| r["stage"] == "warning")
            .cloned()
    });
    assert_eq!(dialog["account"], "acct:1", "{dialog}");
    // Before the user went on past the warning there is no name to send:
    // a submit, where the panel's path takes one, leaves the warning.
    let _submitted = ctl.try_run(&["do", "device_rename::Submit"]);
    ctl.run(&["wait", "idle"]);
    let snapshot = ctl.snapshot();
    assert_eq!(
        rename_dialog(&snapshot).map(|r| r["stage"].clone()),
        Some(json!("warning")),
        "{snapshot}"
    );
    ctl.act("device_rename::Continue", None);
    ctl.until("the name field", Duration::from_secs(10), |s| {
        rename_dialog(s)
            .filter(|r| r["stage"] == "naming")
            .map(|_| ())
    });
}

/// Types `name` into the open rename field and submits it.
fn submit_name(ctl: &Ctl, name: &str) {
    ctl.run(&["type", name]);
    let chars = name.chars().count() as u64;
    ctl.until("the typed name", Duration::from_secs(10), |s| {
        (rename_dialog(s)?["name_chars"].as_u64()? == chars).then_some(())
    });
    ctl.act("device_rename::Submit", None);
}

/// The account manager's form adds an account as a user does, with keys
/// alone: a wrong password is told in the form, which keeps the rest, and
/// the right one closes it and the navigator browses the new account. The
/// user is this test's own, so no seeded user gains a device.
#[test]
#[ignore = "needs the T1b homeserver and the automation build; run it through `just e2e`"]
fn the_form_for_a_new_account_logs_in() {
    const PASSWORD: &str = "synthetic-password";
    let fixture = fixture();
    let localpart = format!("form-{}", fixture.run_id);
    let user = format!("@{localpart}:hs.test");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime for the registration");
    rt.block_on(Peer::register(
        &fixture.homeserver,
        &localpart,
        PASSWORD,
        &fixture.registration_token,
        None,
    ))
    .expect("the user registers");

    let mut ctl = Ctl::new(&fixture);
    ctl.instance = format!("gui-form-{}", fixture.run_id);
    let window = window_mode();
    let launched = ctl.run(&["launch", "--window", &window, "--timeout", "120"]);
    ctl.root = launched["data_root"].as_str().map(PathBuf::from);
    let form = |s: &Value| -> Option<Value> {
        let manager = model(s, "account_manager")?;
        manager["add"].is_object().then(|| manager["add"].clone())
    };

    ctl.run(&["keys", "secondary-shift-a"]);
    ctl.until("the form", Duration::from_secs(10), |s| form(s).map(|_| ()));
    // The fixture's server name leads nowhere, so its address is typed too.
    ctl.run(&["type", &user]);
    ctl.run(&["keys", "alt-h"]);
    ctl.run(&["type", &fixture.homeserver]);
    ctl.run(&["keys", "enter"]);
    ctl.run(&["type", "not-the-password"]);
    ctl.run(&["keys", "enter"]);
    let refused = ctl.until("the refusal", Duration::from_secs(60), |s| {
        form(s).filter(|f| f["sending"] == false && !f["problem"].is_null())
    });
    assert_eq!(refused["problem"], "credentials", "{refused}");
    assert_eq!(refused["password"], false, "{refused}");
    assert_eq!(refused["user_chars"], user.len(), "{refused}");
    assert_eq!(
        ctl.snapshot()["accounts"].as_array().map(Vec::len),
        Some(0),
        "no account was added"
    );

    // Focus is still in the password.
    ctl.run(&["type", PASSWORD]);
    ctl.run(&["keys", "enter"]);
    ctl.until("the account", Duration::from_secs(90), |s| {
        (account_state(s, "acct:1").is_some() && form(s).is_none()).then_some(())
    });
    ctl.run(&["wait", "account", "acct:1", "syncing", "--timeout", "60s"]);
    let rail = ctl.until("the account on the rail", Duration::from_secs(10), |s| {
        Some(model(s, "navigator")?["rail"].clone())
    });
    assert_eq!(rail.as_array().map(Vec::len), Some(1), "{rail}");

    // The window draws the user ID, and the accessibility tree never has it
    // (D92, D96), whatever is open.
    for action in [
        "workspace::OpenNavigator",
        "verification::Open",
        "workspace::OpenSettings",
        "workspace::OpenAccountManager",
        "account_manager::RenameDevice",
        "device_rename::Cancel",
        "account_manager::RemoveAccount",
    ] {
        ctl.run(&["do", action]);
        let dump = ctl.run(&["a11y", "dump", "--unredacted"]).to_string();
        assert!(dump.contains("Account 1"), "{action}: the label names it");
        assert!(!dump.contains(&user), "{action}: the tree has the user ID");
    }
}

/// The account manager in the live window against tuwunel (D23, and
/// "Removing an account" in TODO.md). After a password login `GET /devices`
/// lists the instance's device with no display name. The rename dialog
/// shows its warning first; a name holding the account's localpart comes
/// back flagged and reaches the server not at all; a neutral typed name is
/// what the server then lists. `fixture remove` runs "Remove account" as a
/// user does: the sign-out deletes the device on the server, the actor
/// stops, nothing named after the account's `acct-id` is left in the
/// instance's root, the account keeps its slot as `removed`, and the other
/// account still syncs and sends. Its name sorts last in the tier, which
/// runs its tests in name order, so its message in `general` and the
/// device it removes come after every other test's.
#[test]
#[ignore = "needs the T1b homeserver and the automation build; run it through `just e2e`"]
fn with_the_account_manager_a_renamed_device_shows_on_the_server_and_removal_signs_it_out() {
    let fixture = fixture();
    let mut ctl = Ctl::new(&fixture);
    ctl.instance = format!("gui-remove-{}", fixture.run_id);
    let window = window_mode();
    let launched = ctl.run(&["launch", "--window", &window, "--timeout", "120"]);
    ctl.root = launched["data_root"].as_str().map(PathBuf::from);

    let reader = DeviceReader::login(&fixture, "kyubi-a");
    let before = reader.devices();
    let a = ctl.run(&["fixture", "login", "kyubi-a", "--timeout", "90s"]);
    let b = ctl.run(&["fixture", "login", "kyubi-b", "--timeout", "90s"]);
    assert_eq!(a["account"], "acct:1", "{a}");
    assert_eq!(b["account"], "acct:2", "{b}");
    let added: Vec<(String, Option<String>)> = reader
        .devices()
        .into_iter()
        .filter(|(id, _)| !before.contains_key(id))
        .collect();
    assert_eq!(added.len(), 1, "the login added one device: {added:?}");
    let (device, name) = added.into_iter().next().expect("the instance's device");
    assert_eq!(name, None, "a password login names no device (D23)");

    // A name that holds the localpart is flagged, and nothing is sent.
    open_rename_field(&ctl);
    submit_name(&ctl, &fixture.users["kyubi-a"].localpart);
    let flagged = ctl.until("the flagged name", Duration::from_secs(60), |s| {
        rename_dialog(s)
            .filter(|r| r["stage"] == "flagged")
            .map(|r| r["flagged"].clone())
    });
    assert_eq!(flagged, "localpart");
    assert_eq!(
        reader.devices().get(&device),
        Some(&None),
        "the flagged name did not reach the server"
    );
    ctl.act("device_rename::Cancel", None);
    ctl.until("the dialog closed", Duration::from_secs(10), |s| {
        rename_dialog(s).is_none().then_some(())
    });

    // A neutral typed name reaches the server as typed.
    open_rename_field(&ctl);
    let typed = format!("lantern {}", fixture.run_id);
    submit_name(&ctl, &typed);
    ctl.until("the device renamed", Duration::from_secs(60), |s| {
        rename_dialog(s).is_none().then_some(())
    });
    assert_eq!(
        reader.devices().get(&device),
        Some(&Some(typed)),
        "GET /devices shows the typed name"
    );

    // "Remove account" through the dialog, as a user runs it.
    let snapshot = ctl.snapshot();
    let acct_id = snapshot["accounts"]
        .as_array()
        .and_then(|accounts| accounts.iter().find(|a| a["ref"] == "acct:1"))
        .and_then(|a| a["id"].as_str())
        .expect("account 1's acct-id")
        .to_owned();
    let root = ctl.root.clone().expect("the root");
    let held = names_holding(&root, &acct_id);
    assert!(
        !held.is_empty(),
        "the root names the account's stores after its acct-id before the removal"
    );
    let removed = ctl.run(&["fixture", "remove", "acct:1", "--timeout", "120s"]);
    assert_eq!(removed["removed"], true, "{removed}");
    assert_eq!(removed["kind"], "remove", "{removed}");
    let snapshot = ctl.snapshot();
    assert_eq!(
        account_state(&snapshot, "acct:1").as_deref(),
        Some("removed"),
        "the removed account keeps its slot: {snapshot}"
    );
    assert!(
        !reader.devices().contains_key(&device),
        "the sign-out deleted the device on the server"
    );
    let left = names_holding(&root, &acct_id);
    assert!(
        left.is_empty(),
        "nothing of the account is left of the {} names it had: {left:?}",
        held.len()
    );

    // The other account goes on.
    ctl.run(&["wait", "account", "acct:2", "syncing", "--timeout", "60s"]);
    open_room(&ctl, 2, "general", "navigator::OpenTab");
    ctl.until("account 2's general", Duration::from_secs(60), |s| {
        timeline_in(s, "acct:2", "general").map(|_| ())
    });
    let text = format!("after the removal {}", fixture.run_id);
    send_in(&ctl, "acct:2", "general", &text);
    ctl.until("account 2's message sent", Duration::from_secs(60), |s| {
        let general = timeline_in(s, "acct:2", "general")?;
        matches!(
            row(general, &text)?["state"].as_str(),
            Some("sent" | "remote")
        )
        .then_some(())
    });
    reader.logout();
}

/// Launches this test's own instance, logs `kyubi-a` in as account 1 and
/// waits until it syncs.
fn launch_with_account_1(fixture: &Fixture, name: &str) -> Ctl {
    let mut ctl = Ctl::new(fixture);
    ctl.instance = format!("gui-{name}-{}", fixture.run_id);
    let window = window_mode();
    let launched = ctl.run(&["launch", "--window", &window, "--timeout", "120"]);
    ctl.root = launched["data_root"].as_str().map(PathBuf::from);
    let a = ctl.run(&["fixture", "login", "kyubi-a", "--timeout", "90s"]);
    assert_eq!(a["account"], "acct:1", "{a}");
    ctl.run(&["wait", "account", "acct:1", "syncing", "--timeout", "60s"]);
    ctl
}

/// Has `kyubi-a` in `room`, whether or not an earlier test of the run
/// already brought it there: `peer-a` invites it, which fails for a member,
/// and `kyubi-a` joins, which a member's server answers as done.
fn bring_kyubi_a_into(ctl: &Ctl, room: &str) {
    let _invited = ctl.try_run(&["peer", "peer-a", "invite", room, "kyubi-a"]);
    ctl.run(&["peer", "kyubi-a", "join", room]);
}

/// Steps focus through the centre's groups, then the docks', until the
/// focused panel's model passes `pick`.
#[expect(
    clippy::panic,
    reason = "a test helper: a view that cannot be focused fails the test"
)]
fn focus_view(ctl: &Ctl, what: &str, pick: impl Fn(&Value) -> bool) {
    for step in 0..24 {
        let snapshot = ctl.snapshot();
        if focused_model(&snapshot).is_some_and(&pick) {
            return;
        }
        if step % 8 == 7 {
            ctl.act("tab_group::ToggleDockFocus", None);
        } else {
            ctl.act("tab_group::FocusNext", None);
        }
    }
    panic!("{what} could not be focused");
}

/// Whether a members view lists its members in §38's order (MB-3):
/// creators first, then by power level from the highest, then by name,
/// compared by the folded name's characters, a member with no name last.
/// The view's own `role`, `power` and `name` are read, so the check holds
/// whichever room version made the creator.
fn in_member_order(members: &[Value]) -> bool {
    let creator = |m: &Value| m["role"] == "creator";
    let named_before = |a: &Value, b: &Value| -> bool {
        match (a["name"].as_str(), b["name"].as_str()) {
            (Some(a), Some(b)) => a.to_lowercase() < b.to_lowercase(),
            (Some(_), None) => true,
            _ => false,
        }
    };
    let ranks_before = |a: &Value, b: &Value| -> bool {
        if creator(a) != creator(b) {
            creator(a)
        } else if !creator(a) && a["power"] != b["power"] {
            a["power"].as_i64().unwrap_or_default() > b["power"].as_i64().unwrap_or_default()
        } else {
            named_before(a, b)
        }
    };
    members.windows(2).all(|w| !ranks_before(&w[1], &w[0]))
}

/// The members `view` lists, by display name.
fn member_names(view: &Value) -> Vec<String> {
    view["members"].as_array().map_or_default(|members| {
        members
            .iter()
            .filter_map(|m| m["name"].as_str().map(str::to_owned))
            .collect()
    })
}

/// The selected member of `view`.
fn selected_member(view: &Value) -> Option<&Value> {
    let selected = view["selected"].as_str()?;
    view["members"]
        .as_array()?
        .iter()
        .find(|m| m["ref"] == selected)
}

/// Moves the focused members view's selection with `j`, then `k` once it
/// stops at the end, until `pick` passes the selected member; returns its
/// `user:<k>`.
#[expect(
    clippy::panic,
    reason = "a test helper: a member that cannot be selected fails the test"
)]
fn select_member_by_keys(
    ctl: &Ctl,
    account: &str,
    room: &str,
    pick: impl Fn(&Value) -> bool,
) -> String {
    let mut down = true;
    let mut last = Value::Null;
    for _ in 0..20 {
        let snapshot = ctl.snapshot();
        let view = members_of(&snapshot, account, room).unwrap_or(&Value::Null);
        if let Some(member) = selected_member(view)
            && pick(member)
        {
            return member["ref"].as_str().unwrap_or_default().to_owned();
        }
        let selected = view["selected"].clone();
        if down && !selected.is_null() && selected == last {
            down = false;
        }
        last = selected;
        ctl.run(&["keys", if down { "j" } else { "k" }]);
    }
    panic!("no member of {room} that the test wants could be selected");
}

/// The members view through the live window (TODO.md, "The members view",
/// its T1b step). Account 1 is in the seeded `hall` with `peer-a`, who
/// made it, and `peer-b`, a moderator. From the hall's timeline `timeline::OpenMembers`
/// opens the view, which lists the joined members in §38's order with
/// their roles; `/` and a typed filter narrow it to `peer-b`, and `escape`
/// clears it. `peer-a` invites `kyubi-b`, whom `]` shows among the invited;
/// `[` goes back, and when `kyubi-b` joins from another client the joined
/// list holds it without `r`, in order. `enter` on `peer-a`, with whom
/// account 1 has no direct room, asks whether to start one (`AskChat`);
/// `enter` again (`room::StartDm`) creates it and opens its timeline. Back
/// in the view, `enter` on `peer-a` opens that same room and asks nothing.
/// Reporting a member is the two-account test's
/// `report_from_timeline_and_members`. Its name sorts it after the tier's
/// other tests, whose navigators the new direct room and `kyubi-b` in
/// `hall` would change.
#[test]
#[ignore = "needs the T1b homeserver and the automation build; run it through `just e2e`"]
fn with_the_members_view_members_are_ordered_filtered_followed_and_chatted_with() {
    const ACCOUNT: &str = "acct:1";
    const ROOM: &str = "hall";
    let fixture = fixture();
    let ctl = launch_with_account_1(&fixture, "members");
    bring_kyubi_a_into(&ctl, ROOM);
    focus_room(&ctl, 1, ROOM);
    ctl.act("timeline::OpenMembers", None);
    let listed = ctl.until("the hall's joined members", Duration::from_secs(60), |s| {
        let view = members_of(s, ACCOUNT, ROOM)?;
        (view["state"] == "shown"
            && view["membership"] == "joined"
            && member_names(view).len() >= 3)
            .then(|| view.clone())
    });
    let members = listed["members"].as_array().expect("the members");
    assert!(in_member_order(members), "§38's order: {listed}");
    let role_of = |role: &str| {
        members
            .iter()
            .find(|m| m["name"].as_str().is_some_and(|n| n.contains(role)))
            .map(|m| (m["role"].clone(), m["power"].clone(), m["own"].clone()))
    };
    assert_eq!(
        role_of("peer-b"),
        Some((json!("moderator"), json!(50), json!(false))),
        "{listed}"
    );
    assert_eq!(
        role_of("kyubi-a"),
        Some((json!("user"), json!(0), json!(true))),
        "{listed}"
    );
    let all = members.len();
    focus_view(&ctl, "the members view", |m| {
        m["kind"] == "members" && m["room_name"] == ROOM
    });

    // The filter: `/` focuses its field, the typed text narrows the list
    // to the members whose names hold it, and `escape` clears it.
    ctl.run(&["keys", "/"]);
    ctl.run(&["type", "peer-b"]);
    ctl.until(
        "the list filtered to peer-b",
        Duration::from_secs(10),
        |s| {
            let view = members_of(s, ACCOUNT, ROOM)?;
            let names = member_names(view);
            (view["filter"] == "peer-b" && names.len() == 1 && names[0].contains("peer-b"))
                .then_some(())
        },
    );
    ctl.run(&["keys", "escape"]);
    ctl.until("the filter cleared", Duration::from_secs(10), |s| {
        let view = members_of(s, ACCOUNT, ROOM)?;
        (view["filter"] == "" && member_names(view).len() == all).then_some(())
    });

    // The invited, then a member who joins while the view is open.
    ctl.run(&["peer", "peer-a", "invite", ROOM, "kyubi-b"]);
    ctl.run(&["keys", "]"]);
    ctl.until("kyubi-b among the invited", Duration::from_secs(60), |s| {
        let view = members_of(s, ACCOUNT, ROOM)?;
        (view["membership"] == "invited"
            && member_names(view).iter().any(|n| n.contains("kyubi-b")))
        .then_some(())
    });
    ctl.run(&["keys", "["]);
    ctl.until("the joined members again", Duration::from_secs(10), |s| {
        (members_of(s, ACCOUNT, ROOM)?["membership"] == "joined").then_some(())
    });
    ctl.run(&["peer", "kyubi-b", "join", ROOM]);
    let followed = ctl.until(
        "kyubi-b listed as joined without a refresh",
        Duration::from_secs(60),
        |s| {
            let view = members_of(s, ACCOUNT, ROOM)?;
            (view["membership"] == "joined"
                && member_names(view).iter().any(|n| n.contains("kyubi-b")))
            .then(|| view.clone())
        },
    );
    assert!(
        in_member_order(followed["members"].as_array().expect("the members")),
        "§38's order with kyubi-b: {followed}"
    );

    // A direct chat with peer-a: asked about, started, then opened.
    let peer_a = select_member_by_keys(&ctl, ACCOUNT, ROOM, |m| {
        m["name"].as_str().is_some_and(|n| n.contains("peer-a"))
    });
    ctl.run(&["keys", "enter"]);
    let asked = ctl.until(
        "the question before a direct chat",
        Duration::from_secs(30),
        |s| {
            let chat = &members_of(s, ACCOUNT, ROOM)?["chat"];
            (!chat.is_null()).then(|| chat.clone())
        },
    );
    assert_eq!(asked["member"], peer_a.as_str(), "{asked}");
    ctl.run(&["keys", "enter"]);
    let direct = ctl.until(
        "the new direct room's timeline focused",
        Duration::from_secs(60),
        |s| {
            let m = focused_model(s)?;
            (m["kind"] == "timeline" && m["account"] == ACCOUNT && m["room_name"] != ROOM)
                .then_some(())?;
            m["room"].as_str().map(str::to_owned)
        },
    );
    assert!(
        members_of(&ctl.snapshot(), ACCOUNT, ROOM).is_some_and(|v| v["chat"].is_null()),
        "the question is answered"
    );
    // The account learns the room is direct from its own `m.direct`, which
    // comes back through sync: until then `enter` asks again, and the
    // question is dropped and asked once more.
    let started = Instant::now();
    loop {
        focus_view(&ctl, "the members view", |m| {
            m["kind"] == "members" && m["room_name"] == ROOM
        });
        let view = members_of(&ctl.snapshot(), ACCOUNT, ROOM)
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(view["selected"], peer_a.as_str(), "the selection kept");
        ctl.run(&["keys", "enter"]);
        let opened = ctl.until(
            "the direct room opened, or the question again",
            Duration::from_secs(30),
            |s| {
                if !members_of(s, ACCOUNT, ROOM)?["chat"].is_null() {
                    return Some(false);
                }
                let m = focused_model(s)?;
                (m["kind"] == "timeline" && m["room"] == direct.as_str()).then_some(true)
            },
        );
        if opened {
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "the direct room was still not found a minute after it was made"
        );
        ctl.run(&["keys", "escape"]);
        pause(Duration::from_secs(2));
    }
    let shown = panels(&ctl.snapshot())
        .into_iter()
        .filter(|p| p["model"]["kind"] == "timeline" && p["model"]["room"] == direct.as_str())
        .count();
    assert_eq!(shown, 1, "the direct room opened once, no second room");
}

/// The navigator's entry of `room`, browsing `account`.
fn nav_entry<'a>(snapshot: &'a Value, account: &str, room: &str) -> Option<&'a Value> {
    let nav = model(snapshot, "navigator")?;
    if nav["account"] != account {
        return None;
    }
    nav["entries"]
        .as_array()?
        .iter()
        .find(|e| e["name"] == room)
}

/// What a room entry's label says of its marks, from the snapshot's
/// `unread`, `count` and `mentions` (`labels::marks_text`, D1145).
fn badge_text(entry: &Value) -> String {
    let number = |of: &str| entry[of].as_u64().unwrap_or_default();
    let (count, mentions) = (number("count"), number("mentions"));
    let mentioned = match mentions {
        1 => "1 mention".to_owned(),
        _ => format!("{mentions} mentions"),
    };
    match (count > mentions, mentions) {
        (true, 0) => format!("{count} unread"),
        (true, _) => format!("{count} unread, {mentioned}"),
        (false, 0) if entry["unread"] == true => "unread".to_owned(),
        (false, 0) => "nothing unread".to_owned(),
        (false, _) => mentioned,
    }
}

/// Whether `head` is a row label's time, `YYYY-MM-DD HH:MM`, whose minute
/// agrees with `ms` in some zone: a zone's offset is a whole number of
/// quarter hours, so the minutes differ by a multiple of 15. The test
/// reads no time zone itself.
fn is_row_time(head: &str, ms: u64) -> bool {
    let shape = "dddd-dd-dd dd:dd";
    let shaped = head.len() == shape.len()
        && head.chars().zip(shape.chars()).all(|(c, s)| match s {
            'd' => c.is_ascii_digit(),
            other => c == other,
        });
    let minute: Option<u64> = head.get(14..16).and_then(|m| m.parse().ok());
    let utc_minute = (ms / 60_000) % 60;
    shaped && minute.is_some_and(|m| (m + 60 - utc_minute).is_multiple_of(15))
}

/// The labels 11B added, read from GPUI's tree (TODO.md, "Labels that need
/// data the models lack"): account 1's `archive` entry in the navigator
/// says its marks as the snapshot gives them, once the room
/// has something unread, and the row of `text` in the archive's timeline
/// reads "sender, time, text", its time the snapshot's in the local zone.
#[expect(
    clippy::panic,
    reason = "a T1b step: a label that never matches fails the test with what it found"
)]
fn entry_and_row_labels(ctl: &Ctl, sender: &str, text: &str) {
    use super::a11y;
    const ACCOUNT: &str = "acct:1";
    ctl.act("workspace::OpenNavigator", None);
    ctl.act("navigator::BrowseAccount", Some(json!({ "account": 1 })));
    ctl.until("the archive's entry unread", Duration::from_secs(60), |s| {
        (nav_entry(s, ACCOUNT, "archive")?["unread"] == true).then_some(())
    });
    let mut matched = None;
    let mut seen = Vec::new();
    for _ in 0..20 {
        ctl.run(&["wait", "idle"]);
        let before = ctl.snapshot();
        let dump = ctl.run(&["a11y", "dump", "--unredacted"]);
        let after = ctl.snapshot();
        let (Some(entry), Some(again)) = (
            nav_entry(&before, ACCOUNT, "archive"),
            nav_entry(&after, ACCOUNT, "archive"),
        ) else {
            continue;
        };
        if entry != again {
            continue;
        }
        let nodes = a11y::nodes(&dump).expect("the dump has nodes");
        seen = nodes
            .values()
            .filter(|n| a11y::role(n) == "ListBoxOption")
            .filter(|n| a11y::element_name(n).is_some_and(|e| e.starts_with("entry-")))
            .map(|n| a11y::label(n).to_owned())
            .filter(|l| l.starts_with("archive, "))
            .collect();
        let wanted = format!("archive, {}, as ", badge_text(entry));
        if seen.iter().any(|l| l.starts_with(&wanted)) {
            matched = Some(seen.clone());
            break;
        }
        pause(Duration::from_millis(500));
    }
    let Some(matched) = matched else {
        panic!("the archive entry's label never matched the snapshot's badge: {seen:?}");
    };
    assert_eq!(matched.len(), 1, "one archive entry: {matched:?}");

    // The row's label, while the archive's timeline draws the row.
    let started = Instant::now();
    loop {
        let snapshot = ctl.snapshot();
        let (panel, row_seen) = panels(&snapshot)
            .into_iter()
            .find(|p| {
                p["model"]["kind"] == "timeline"
                    && p["model"]["account"] == ACCOUNT
                    && p["model"]["room_name"] == "archive"
            })
            .and_then(|p| Some((p["id"].as_u64()?, row(&p["model"], text)?.clone())))
            .expect("the archive's timeline holds the row");
        let key = row_seen["ref"]
            .as_str()
            .and_then(|r| r.strip_prefix("msg:"))
            .expect("the row's key")
            .to_owned();
        let ms = row_seen["time"].as_u64().expect("the row's time");
        let element = format!("row-{panel}-{key}");
        let dump = ctl.run(&["a11y", "dump", "--unredacted"]);
        let nodes = a11y::nodes(&dump).expect("the dump has nodes");
        let label = nodes
            .values()
            .find(|n| a11y::element_name(n) == Some(element.as_str()))
            .map(|n| a11y::label(n).to_owned());
        if let Some(label) = label {
            let head = format!("{sender}, ");
            let Some(rest) = label.strip_prefix(&head) else {
                panic!("the label starts with the sender: {label}");
            };
            let time = rest.get(..16).unwrap_or_default();
            assert!(
                is_row_time(time, ms),
                "the label's time agrees with the row's {ms}: {label}"
            );
            assert!(
                rest.get(16..)
                    .is_some_and(|t| t.starts_with(&format!(", {text}"))),
                "the label's text follows its time: {label}"
            );
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "the archive's timeline never drew the row {element}"
        );
        pause(Duration::from_millis(500));
    }
}

/// Desktop notifications at the `sender` and `full` levels and under "do
/// not disturb", and the labels 11B added (TODO.md, "Desktop notifications,
/// what the closed item left" and "Labels that need data the models
/// lack"). Account 1 alone is in the seeded `archive`, so each message
/// `peer-a` sends there is one notification, which the automation session
/// withholds and counts. The archive's timeline is open but not focused,
/// so nothing reads its messages; it is set to "All messages", since by
/// default only mentions notify (D500). At `notifications.details.content = sender` the
/// body is "sender: New message"; at `full` it is "sender: text" (the room
/// is not encrypted). With do-not-disturb on for one minute a message is
/// shown in the timeline and not counted; once the minute is over, by the
/// timer alone, the next message is counted, and only it. The room's part
/// of the title is not read (Q265).
#[test]
#[ignore = "needs the T1b homeserver and the automation build; run it through `just e2e`"]
fn with_the_notifier_the_content_levels_and_do_not_disturb_hold_and_labels_read() {
    const ACCOUNT: &str = "acct:1";
    const ROOM: &str = "archive";
    let fixture = fixture();
    let ctl = launch_with_account_1(&fixture, "notifier");
    bring_kyubi_a_into(&ctl, ROOM);
    focus_room(&ctl, 1, ROOM);
    ctl.act("notifications::SetLevel", Some(json!({ "level": "all" })));
    let withheld = |s: &Value| s["notifications"]["withheld"].as_u64().unwrap_or_default();
    let body = |s: &Value| {
        s["notifications"]["latest_body"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    let set_content = |level: &str| {
        focus_room(&ctl, 1, ROOM);
        ctl.act("workspace::OpenSettings", None);
        ctl.until("the settings editor", Duration::from_secs(10), |s| {
            model(s, "settings").map(|_| ())
        });
        ctl.act(
            "settings_editor::SetTarget",
            Some(json!({ "scope": "application" })),
        );
        let editor = set_in_editor(&ctl, "notifications.details.content", level);
        assert_eq!(editor["error"], false, "{editor}");
        let row = setting(&editor, "notifications.details.content").expect("a row");
        assert_eq!(row["value"], format!("\"{level}\""), "{editor}");
        ctl.act("tab_group::Close", None);
        // Away from the archive's timeline, so nothing reads its messages.
        ctl.act("workspace::OpenNavigator", None);
    };

    // `sender`: the sender's name and no text.
    set_content("sender");
    let before = withheld(&ctl.snapshot());
    let text = format!("at sender {}", fixture.run_id);
    ctl.run(&["peer", "peer-a", "send", ROOM, &text]);
    let seen = ctl.until(
        "the sender-level notification",
        Duration::from_secs(60),
        |s| {
            (withheld(s) > before && body(s).ends_with(": New message"))
                .then(|| s["notifications"].clone())
        },
    );
    assert_eq!(seen["delivery"], "withheld");
    assert_eq!(seen["posted"], 0, "nothing reached the OS");
    let latest = seen["latest_body"].as_str().unwrap_or_default();
    assert!(
        !latest.contains(&text),
        "no message text at `sender`: {seen}"
    );
    let sender = latest
        .strip_suffix(": New message")
        .expect("sender: New message")
        .to_owned();
    assert!(!sender.is_empty(), "the sender is named: {seen}");
    assert!(
        seen["latest_title"]
            .as_str()
            .is_some_and(|t| t.contains("Account 1")),
        "the title names the account: {seen}"
    );

    // `full`: the sender's name and the text, one notification.
    set_content("full");
    let before = withheld(&ctl.snapshot());
    let text = format!("at full {}", fixture.run_id);
    ctl.run(&["peer", "peer-a", "send", ROOM, &text]);
    let wanted = format!("{sender}: {text}");
    let after = ctl.until(
        "the full-level notification",
        Duration::from_secs(60),
        |s| (body(s) == wanted).then(|| withheld(s)),
    );
    assert_eq!(after, before + 1, "one notification for one message");

    // Do-not-disturb for one minute: a message while it holds is shown in
    // the timeline and not counted, and the minute ends by itself.
    ctl.act("notifications::DoNotDisturb", Some(json!({ "minutes": 1 })));
    ctl.until("do-not-disturb on", Duration::from_secs(10), |s| {
        (s["notifications"]["do_not_disturb"] == true).then_some(())
    });
    let before = withheld(&ctl.snapshot());
    let quiet = format!("while not disturbed {}", fixture.run_id);
    ctl.run(&["peer", "peer-a", "send", ROOM, &quiet]);
    ctl.until(
        "the quiet message in the archive",
        Duration::from_secs(60),
        |s| row(timeline_in(s, ACCOUNT, ROOM)?, &quiet).map(|_| ()),
    );
    assert_eq!(
        ctl.snapshot()["notifications"]["do_not_disturb"],
        true,
        "the message arrived inside the minute"
    );
    ctl.until(
        "do-not-disturb ended by its timer",
        Duration::from_secs(120),
        |s| (s["notifications"]["do_not_disturb"] == false).then_some(()),
    );
    let loud = format!("after the minute {}", fixture.run_id);
    ctl.run(&["peer", "peer-a", "send", ROOM, &loud]);
    let wanted = format!("{sender}: {loud}");
    let after = ctl.until(
        "the next message's notification",
        Duration::from_secs(60),
        |s| (body(s) == wanted).then(|| withheld(s)),
    );
    assert_eq!(
        after,
        before + 1,
        "only the message after the minute was counted"
    );

    entry_and_row_labels(&ctl, &sender, &loud);
}

/// The tab group of the centre or a dock that holds panel `panel`, as its
/// panels.
fn group_holding(snapshot: &Value, panel: u64) -> Option<Vec<Value>> {
    fn walk(node: &Value, panel: u64) -> Option<Vec<Value>> {
        if let Some(panels) = node.get("panels").and_then(Value::as_array)
            && panels.iter().any(|p| p["id"].as_u64() == Some(panel))
        {
            return Some(panels.clone());
        }
        node.get("children")
            .and_then(Value::as_array)?
            .iter()
            .find_map(|child| walk(child, panel))
    }
    snapshot["regions"]
        .as_array()?
        .iter()
        .find_map(|region| walk(&region["tree"], panel))
}

/// The focused thread panel's model, once it shows the thread rooted at
/// the message `root`.
fn thread_showing<'a>(snapshot: &'a Value, root: &str) -> Option<&'a Value> {
    focused_model(snapshot).filter(|m| m["kind"] == "thread" && m["root_text"] == root)
}

/// The status line's text, read from GPUI's tree: the snapshot does not
/// carry it. Empty when the dump has no status line.
fn status_line(ctl: &Ctl) -> String {
    use super::a11y;
    let dump = ctl.run(&["a11y", "dump", "--unredacted"]);
    a11y::nodes(&dump)
        .and_then(|nodes| {
            nodes
                .values()
                .find(|n| a11y::element_name(n) == Some("status-line"))
        })
        .map_or_default(|n| a11y::label(n).to_owned())
}

/// `/broadcast --group` in a thread's composer (D132): the thread, whose
/// root is `root`, and its room's timeline are the tabs of one group, so the
/// text goes to each once: as a reply in the thread, after `earlier`, and as
/// an ordinary message in the room. One account sends, so nothing is asked.
fn to_the_tab_group(ctl: &Ctl, fixture: &Fixture, root: &str, earlier: &str) {
    let text = format!("to the tab group {}", fixture.run_id);
    let command = format!("/broadcast --group {text}");
    ctl.run(&["type", &command]);
    let chars = command.chars().count() as u64;
    ctl.until("the command", Duration::from_secs(10), |s| {
        (thread_showing(s, root)?["draft_chars"].as_u64()? == chars).then_some(())
    });
    ctl.act("composer::Send", None);
    let of_text = |model: &Value| {
        model["rows"]
            .as_array()
            .map_or(0, |rows| rows.iter().filter(|r| r["text"] == *text).count())
    };
    ctl.until("the text in the thread", Duration::from_secs(60), |s| {
        let thread = thread_showing(s, root)?;
        let done = s["broadcast"]["run"].is_null() && s["broadcast"]["unsent"].is_null();
        (done
            && of_text(thread) == 1
            && row(thread, earlier).is_some()
            && thread["draft_chars"] == 0)
            .then_some(())
    });
    ctl.run(&[
        "peer",
        "peer-a",
        "wait",
        "general",
        &text,
        "--timeout",
        "60s",
    ]);
    assert_eq!(status_line(ctl), "Sent to 2 rooms");
}

/// The names of the thread events in the app's log outline after record
/// `seen`, by name alone (D22).
fn thread_events_after(ctl: &Ctl, seen: u64) -> Vec<String> {
    let since = seen.to_string();
    let logs = ctl.run(&["logs", "--since", &since]);
    logs["records"].as_array().map_or_default(|records| {
        records
            .iter()
            .filter(|r| r["seq"].as_u64().is_some_and(|q| q > seen))
            .filter_map(|r| r["name"].as_str().map(str::to_owned))
            .filter(|n| n.starts_with("account.thread"))
            .collect()
    })
}

/// Waits for `threads::NextUnread`, pressed in a thread panel after log
/// record `seen`, to show thread `thread` in the focused panel. The move
/// decides from the room's thread list, which the first press loads
/// (`account.threads_paged`), not from the timeline row's mark the step
/// waited on. A notice that ends the move without it, or a time-out, fails
/// with which way the move went: the status line before and after, and the
/// thread events since the press.
#[expect(
    clippy::panic,
    reason = "a test helper: a move that ends elsewhere fails the test, with what it showed"
)]
fn unread_move(ctl: &Ctl, thread: &Value, seen: u64, status_before: &str) {
    const ENDED: [&str; 3] = [
        "No other unread thread",
        "The room's threads could not be loaded",
        "Stayed in this thread: its reply has a draft",
    ];
    let started = Instant::now();
    loop {
        let snapshot = ctl.snapshot();
        if focused_model(&snapshot).is_some_and(|m| m["kind"] == "thread" && m["thread"] == *thread)
        {
            return;
        }
        let status = status_line(ctl);
        // A notice already there before the press is not this move's.
        let ended = status != status_before && ENDED.iter().any(|e| status.contains(e));
        if ended || started.elapsed() > Duration::from_secs(60) {
            let events = thread_events_after(ctl, seen);
            panic!(
                "the unread move did not show the first thread ({}); status line before \
                 the press {status_before:?}, now {status:?}; thread events since the \
                 press {events:?}; last snapshot: {snapshot}",
                if ended { "it ended" } else { "timed out" }
            );
        }
        pause(Duration::from_millis(500));
    }
}

/// The threads module's tab mode and its unread move through the live
/// window (TODO.md, "Threads: the rest of the module": `messages.threads.open_in =
/// "tab"` and `threads::NextUnread`, their T1b checks). With
/// `messages.threads.open_in = tab`, `t` on a message in account 1's `general` opens
/// its thread as a tab in the timeline's own group; account 1 replies
/// there, and subscribes where the server offers subscriptions, so the
/// thread counts for it (TH-5). `t` on a second message opens its thread in
/// place of the first's tab (`messages.threads.tab_replaces`). `peer-a` replies in
/// the first thread, whose root's row then shows it unread, and `n` in the
/// second thread's panel shows the first thread in the panel's place.
#[test]
#[ignore = "needs the T1b homeserver and the automation build; run it through `just e2e`"]
fn with_the_threads_module_threads_open_as_tabs_and_next_unread_moves() {
    const ACCOUNT: &str = "acct:1";
    const ROOM: &str = "general";
    let fixture = fixture();
    let ctl = launch_with_account_1(&fixture, "threads");
    focus_room(&ctl, 1, ROOM);
    ctl.act("workspace::OpenSettings", None);
    ctl.until("the settings editor", Duration::from_secs(10), |s| {
        model(s, "settings").map(|_| ())
    });
    ctl.act(
        "settings_editor::SetTarget",
        Some(json!({ "scope": "application" })),
    );
    let editor = set_in_editor(&ctl, "messages.threads.open_in", "tab");
    assert_eq!(editor["error"], false, "{editor}");
    assert_eq!(
        setting(&editor, "messages.threads.open_in").expect("a row")["value"],
        "\"tab\"",
        "{editor}"
    );
    ctl.act("tab_group::Close", None);

    let first = format!("first root {}", fixture.run_id);
    let second = format!("second root {}", fixture.run_id);
    ctl.run(&["peer", "peer-a", "send", ROOM, &first]);
    ctl.run(&["peer", "peer-a", "send", ROOM, &second]);
    let timeline = focus_room(&ctl, 1, ROOM);
    let refs = ctl.until("both roots in general", Duration::from_secs(60), |s| {
        let general = focused_timeline(s, ACCOUNT, ROOM)?;
        let a = row(general, &first)?["ref"].as_str()?.to_owned();
        let b = row(general, &second)?["ref"].as_str()?.to_owned();
        Some((a, b))
    });

    // The first thread, as a tab in the timeline's group.
    select_row(&ctl, ACCOUNT, ROOM, &refs.0);
    ctl.run(&["keys", "t"]);
    let opened = ctl.until("the first thread's panel", Duration::from_secs(30), |s| {
        thread_showing(s, &first)?;
        s["focus_panel"].as_u64()
    });
    let group = group_holding(&ctl.snapshot(), opened).expect("the thread panel's group");
    assert!(
        group.iter().any(|p| p["id"].as_u64() == Some(timeline)),
        "the thread is a tab in its timeline's group: {group:?}"
    );
    let answer = format!("account 1 in the first thread {}", fixture.run_id);
    ctl.act("threads::ReplyInThread", None);
    ctl.run(&["type", &answer]);
    let chars = answer.chars().count() as u64;
    ctl.until("the thread's draft", Duration::from_secs(10), |s| {
        (thread_showing(s, &first)?["draft_chars"].as_u64()? == chars).then_some(())
    });
    ctl.act("composer::Send", None);
    let replied = ctl.until(
        "account 1's reply in the thread",
        Duration::from_secs(30),
        |s| {
            let thread = thread_showing(s, &first)?;
            thread["rows"]
                .as_array()?
                .iter()
                .any(|r| r["text"] == answer.as_str())
                .then(|| thread.clone())
        },
    );
    to_the_tab_group(&ctl, &fixture, &first, &answer);
    if replied["subscription_offered"] == true && replied["subscription"] != "subscribed" {
        ctl.act("threads::ToggleSubscription", None);
        ctl.until("the thread subscribed", Duration::from_secs(30), |s| {
            (thread_showing(s, &first)?["subscription"] == "subscribed").then_some(())
        });
    }

    // The second thread takes the first's tab.
    ctl.act("threads::FocusParent", None);
    ctl.until("general focused again", Duration::from_secs(10), |s| {
        focused_timeline(s, ACCOUNT, ROOM).map(|_| ())
    });
    select_row(&ctl, ACCOUNT, ROOM, &refs.1);
    ctl.run(&["keys", "t"]);
    let second_panel = ctl.until("the second thread's panel", Duration::from_secs(30), |s| {
        thread_showing(s, &second)?;
        s["focus_panel"].as_u64()
    });
    let snapshot = ctl.snapshot();
    let group = group_holding(&snapshot, second_panel).expect("the thread panel's group");
    let threads = group
        .iter()
        .filter(|p| p["model"]["kind"] == "thread")
        .count();
    assert_eq!(threads, 1, "one thread tab, the second's: {group:?}");
    assert!(
        group.iter().any(|p| p["id"].as_u64() == Some(timeline)),
        "still in the timeline's group: {group:?}"
    );
    assert!(
        !panels(&snapshot)
            .into_iter()
            .any(|p| p["model"]["kind"] == "thread" && p["model"]["root_text"] == first.as_str()),
        "the first thread's tab was replaced"
    );

    // The peer's reply makes the first thread unread; `n` goes to it.
    let theirs = format!("peer-a in the first thread {}", fixture.run_id);
    ctl.run(&["peer", "peer-a", "thread", ROOM, &theirs, "--root", &first]);
    let root = ctl.until("the first thread unread", Duration::from_secs(60), |s| {
        let t = row(timeline_in(s, ACCOUNT, ROOM)?, &first)?["thread"].clone();
        matches!(t["mark"].as_str(), Some("unread" | "mention")).then_some(t)
    });
    assert!(
        thread_showing(&ctl.snapshot(), &second).is_some(),
        "the second thread's panel still has focus"
    );
    let seen = last_log_seq(&ctl);
    let status_before = status_line(&ctl);
    ctl.run(&["keys", "n"]);
    // The panel the move fills is told apart by its thread's key, which
    // it has at once; its root comes with the thread's history.
    unread_move(&ctl, &root["thread"], seen, &status_before);
    // Its rows come after its key: an account's asks for a thread's rows
    // wait for their turn (D332).
    ctl.until(
        "the first thread's rows, with the peer's reply",
        Duration::from_secs(30),
        |s| {
            focused_model(s)
                .filter(|m| m["kind"] == "thread" && m["thread"] == root["thread"])?["rows"]
                .as_array()?
                .iter()
                .any(|r| r["text"] == theirs.as_str())
                .then_some(())
        },
    );
    // The thread had been open before: a reopen pages its history through
    // the thread's event cache until its start, so it names its root and
    // shows the root's row as a thread opened with `t` does (TODO.md,
    // "Threads: the rest of the module", NextUnread).
    let started = Instant::now();
    loop {
        let snapshot = ctl.snapshot();
        let shown = focused_model(&snapshot)
            .filter(|m| m["kind"] == "thread" && m["thread"] == root["thread"]);
        let named = shown.is_some_and(|m| {
            m["root_text"] == first.as_str()
                && m["root_sender"].as_str().is_some_and(|s| !s.is_empty())
                && m["rows"]
                    .as_array()
                    .is_some_and(|rows| rows.iter().any(|r| r["text"] == first.as_str()))
        });
        if named {
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "the panel the move filled names its root and shows its row: {shown:?}"
        );
        pause(Duration::from_millis(500));
    }
    let snapshot = ctl.snapshot();
    let panel = snapshot["focus_panel"].as_u64().expect("a focused panel");
    let group = group_holding(&snapshot, panel).expect("the thread panel's group");
    assert!(
        group.iter().any(|p| p["id"].as_u64() == Some(timeline)),
        "the thread stays in its timeline's group: {group:?}"
    );
}

/// How long one in-room verification step may take in the window: up to
/// 150 seconds against tuwunel v2.1.0 (Q125), with room for the snapshot
/// polls.
const VERIFY_STEP: Duration = Duration::from_secs(180);

/// A `kyubi-ctl` call left running in the background, such as `peer
/// verify`: its standard error is read line by line as it comes, and its
/// answer once it ends. A call still running when the test ends, on success
/// or failure, is killed.
struct Background {
    child: Child,
    lines: mpsc::Receiver<String>,
    /// The standard-error lines read so far, for a failure's message.
    seen: Vec<String>,
    stdout: Option<JoinHandle<String>>,
}

impl Ctl {
    /// Starts one subcommand in the background.
    fn spawn(&self, args: &[&str]) -> Background {
        let mut child = Command::new(&self.exe)
            .args(["--fixture", self.fixture, "--instance", &self.instance])
            .arg("--fixture-file")
            .arg(&self.fixture_file)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("kyubi-ctl starts in the background");
        let stderr = child.stderr.take().expect("the call's standard error");
        let stdout = child.stdout.take().expect("the call's standard output");
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let stdout = std::thread::spawn(move || {
            let mut out = String::new();
            let _read = BufReader::new(stdout).read_to_string(&mut out);
            out
        });
        Background {
            child,
            lines,
            seen: Vec::new(),
            stdout: Some(stdout),
        }
    }
}

impl Background {
    /// The first standard-error line, read as JSON, that `pick` takes,
    /// within `within`.
    #[expect(
        clippy::panic,
        reason = "a test helper: a line that does not come fails the test, with what came"
    )]
    fn line<T>(&mut self, what: &str, within: Duration, pick: impl Fn(&Value) -> Option<T>) -> T {
        let deadline = Instant::now() + within;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(line) => {
                    let value = serde_json::from_str(&line).unwrap_or(Value::Null);
                    self.seen.push(line);
                    if let Some(found) = pick(&value) {
                        return found;
                    }
                }
                Err(e) => {
                    let ended = self.child.try_wait();
                    panic!(
                        "no line with {what} ({e}); the call {ended:?}, its standard error: {:?}",
                        self.seen
                    );
                }
            }
        }
    }

    /// Waits up to `within` for the call to end; answers whether it
    /// succeeded, and its JSON answer.
    #[expect(
        clippy::panic,
        reason = "a test helper: a call that does not end fails the test, with what it wrote"
    )]
    fn finish(&mut self, within: Duration) -> (bool, Value) {
        let deadline = Instant::now() + within;
        let status = loop {
            if let Ok(Some(status)) = self.child.try_wait() {
                break status;
            }
            if Instant::now() > deadline {
                self.seen.extend(self.lines.try_iter());
                panic!(
                    "the background call did not end in time; its standard error: {:?}",
                    self.seen
                );
            }
            pause(Duration::from_millis(250));
        };
        let out = self
            .stdout
            .take()
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        self.seen.extend(self.lines.try_iter());
        let answer = match serde_json::from_str::<Value>(&out) {
            Ok(answer) => answer,
            Err(_) => json!({ "unparsed": out, "stderr": self.seen }),
        };
        (status.success(), answer)
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _killed = self.child.kill();
            let _reaped = self.child.wait();
        }
    }
}

/// The verification panel of `account`.
fn verification_of<'a>(snapshot: &'a Value, account: &str) -> Option<&'a Value> {
    panels(snapshot)
        .into_iter()
        .filter_map(|p| p.get("model"))
        .find(|m| m["kind"] == "verification" && m["account"] == account)
}

/// The latest verification of account 1's panel.
fn latest_flow(snapshot: &Value) -> Option<&Value> {
    verification_of(snapshot, "acct:1")?["flows"]
        .as_array()?
        .last()
}

/// Whether `flow` offers `action` at its step.
fn offers(flow: &Value, action: &str) -> bool {
    flow["actions"]
        .as_array()
        .is_some_and(|a| a.iter().any(|x| x == action))
}

/// Moves the focus through the tab groups until the focused panel's model
/// is `kind`, as the reporting steps do for the members view.
#[expect(
    clippy::panic,
    reason = "a T1b step: a panel that cannot be focused fails the test"
)]
fn focus_kind(ctl: &Ctl, kind: &str) {
    for step in 0..24 {
        let snapshot = ctl.snapshot();
        if focused_model(&snapshot).is_some_and(|m| m["kind"] == kind) {
            return;
        }
        if step % 8 == 7 {
            ctl.act("tab_group::ToggleDockFocus", None);
        } else {
            ctl.act("tab_group::FocusNext", None);
        }
    }
    panic!("the {kind} panel could not be focused");
}

/// Seeds the `rooms` scenario into a copy of the run's fixture file, in a
/// directory of the test's own, and returns the directory and the copy.
fn seed_rooms_copy(running: &Fixture, ctl: &Ctl, test: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("kyubi-e2e-{test}-{}", running.run_id));
    let _gone = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the test's directory");
    let copy = dir.join("fixture.json");
    std::fs::copy(&ctl.fixture_file, &copy).expect("the fixture copies");
    let out = Command::new(&ctl.exe)
        .arg("--fixture-file")
        .arg(&copy)
        .args(["fixture", "load", "rooms", "--seed"])
        .output()
        .expect("kyubi-ctl starts");
    assert!(
        out.status.success(),
        "fixture load rooms --seed: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    (dir, copy)
}

/// A `kyubi-ctl peer` call running in the background, killed if the test
/// fails before it ends, so it does not outlive the test.
struct PeerCall(Option<Child>);

impl Drop for PeerCall {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _killed = child.kill();
            let _reaped = child.wait();
        }
    }
}

impl PeerCall {
    /// Ends the call, giving it up to 20 seconds to end by itself (a
    /// cancelled flow ends it), and returns what it printed: its answer
    /// and the stderr lines `lines` still holds. For a failure message.
    fn finish(&mut self, lines: &mpsc::Receiver<String>) -> String {
        let Some(mut child) = self.0.take() else {
            return String::from("(the call had ended)");
        };
        let started = Instant::now();
        while matches!(child.try_wait(), Ok(None)) && started.elapsed() < Duration::from_secs(20) {
            pause(Duration::from_millis(250));
        }
        let _killed = child.kill();
        let out = child.wait_with_output().map_or_else(
            |e| format!("(unreadable: {e})"),
            |o| String::from_utf8_lossy(&o.stdout).into_owned(),
        );
        let stderr: Vec<String> = lines.try_iter().collect();
        format!("answer {out}; stderr {stderr:?}")
    }
}

/// Polls the snapshot, as `Ctl::until` does, for a step of the
/// verification flow. When the flow is cancelled, or the step does not
/// come within [`VERIFY_STEP`], it fails with what the peer's call printed:
/// the snapshot does not say which side cancelled, and the peer's answer
/// does.
#[expect(
    clippy::panic,
    reason = "a T1b step: a step that does not come fails the test, with the peer's side"
)]
fn until_flow<T>(
    ctl: &Ctl,
    what: &str,
    peer: &mut PeerCall,
    lines: &mpsc::Receiver<String>,
    check: impl Fn(&Value) -> Option<T>,
) -> T {
    let started = Instant::now();
    loop {
        let snapshot = ctl.snapshot();
        if let Some(found) = check(&snapshot) {
            return found;
        }
        let flow = latest_flow(&snapshot).cloned().unwrap_or(Value::Null);
        let cancelled = flow["step"] == "cancelled";
        if cancelled || started.elapsed() >= VERIFY_STEP {
            let why = if cancelled {
                "the flow was cancelled"
            } else {
                "timed out"
            };
            let said = peer.finish(lines);
            panic!("{why} waiting for {what}; the flow: {flow}; the peer's call: {said}");
        }
        pause(Duration::from_millis(250));
    }
}

/// Selects a member of `chat`'s focused members view other than the
/// account itself.
#[expect(
    clippy::panic,
    reason = "a T1b step: a member that cannot be selected fails the test"
)]
fn select_other_member(ctl: &Ctl, room: &str) {
    for _ in 0..10 {
        let snapshot = ctl.snapshot();
        let view = members_of(&snapshot, "acct:1", room).unwrap_or(&Value::Null);
        let current = view["selected"].as_str();
        let own = view["members"]
            .as_array()
            .and_then(|m| m.iter().find(|m| m["ref"].as_str() == current))
            .map(|m| m["own"] == true);
        if own == Some(false) {
            return;
        }
        ctl.act("members::SelectNext", None);
    }
    panic!("no member of {room} other than the account could be selected");
}

/// Verification with another user through the verification panel's named
/// actions (testing-and-automation.md, E2EE scenarios, the T1b steps), the
/// peer's side played by `kyubi-ctl peer peer-a verify chat`, the call
/// TODO.md's "A live run of `kyubi-ctl peer verify`" asks for. The test
/// seeds its own copy of the `rooms` scenario, so `kyubi-a` is a user no
/// other test logs in, with the identity and recovery key the seeder gave
/// it, and `chat` is the direct room it shares with `peer-a`.
///
/// The peer runs in the background and answers: it gives itself a
/// cross-signing identity and waits for a request in `chat`. Once the
/// peer's profile says that kyubi holds that identity, so that kyubi's room
/// key for `chat` goes to the peer's signed device
/// (`IdentityBasedStrategy`), `members::RequestVerification` asks the
/// selected member, and the verification panel takes the flow through
/// `verification::StartSas` and `verification::Confirm`. The seven emoji
/// in the snapshot are the ones the peer printed before it confirmed, and
/// the SAS ends `sas_done` on both sides. Its name sorts it before the
/// account-manager test, which must stay last in the tier.
#[test]
#[ignore = "needs the T1b homeserver and the automation build; run it through `just e2e`"]
fn verification_with_a_peer_user_runs_through_the_panels_named_actions() {
    let running = fixture();
    let mut ctl = Ctl::new(&running);
    let (dir, copy) = seed_rooms_copy(&running, &ctl, "gui-verify");
    let seeded = Fixture::load(&copy).expect("the seeded fixture file loads");
    ctl.fixture = "rooms";
    ctl.fixture_file = copy;
    ctl.instance = format!("gui-verify-{}", seeded.run_id);
    let window = window_mode();
    let launched = ctl.run(&["launch", "--window", &window, "--timeout", "120"]);
    ctl.root = launched["data_root"].as_str().map(PathBuf::from);
    let login = ctl.run(&["fixture", "login", "kyubi-a", "--timeout", "90s"]);
    assert_eq!(login["account"], "acct:1", "{login}");
    ctl.run(&["wait", "account", "acct:1", "syncing", "--timeout", "60s"]);

    // The peer's side, in the background; its emoji come on stderr.
    let mut peer = PeerCall(Some(
        Command::new(&ctl.exe)
            .args(["--fixture", ctl.fixture, "--instance", &ctl.instance])
            .arg("--fixture-file")
            .arg(&ctl.fixture_file)
            .args(["peer", "peer-a", "verify", "chat", "--timeout", "600s"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("kyubi-ctl peer starts"),
    ));
    let stderr = peer
        .0
        .as_mut()
        .and_then(|c| c.stderr.take())
        .expect("the peer's stderr");
    let (lines_tx, lines) = mpsc::channel::<String>();
    let reader = std::thread::spawn(move || {
        use std::io::BufRead as _;
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if lines_tx.send(line).is_err() {
                break;
            }
        }
    });

    // The members view of `chat`, with the peer selected.
    open_room(&ctl, 1, "chat", "navigator::OpenTab");
    ctl.until("account 1's chat", Duration::from_secs(60), |s| {
        timeline_in(s, "acct:1", "chat").map(|_| ())
    });
    ctl.act("timeline::OpenMembers", None);
    ctl.until("chat's members", Duration::from_secs(60), |s| {
        let view = members_of(s, "acct:1", "chat")?;
        (view["state"] == "shown" && view["members"].as_array()?.len() >= 2).then_some(())
    });
    focus_kind(&ctl, "members");
    select_other_member(&ctl, "chat");
    // Kyubi holds the peer's new identity once its sync has brought the
    // device-list change and the key query has run.
    ctl.act("person::Open", None);
    ctl.until("the peer's identity in the profile", VERIFY_STEP, |s| {
        panels(s)
            .into_iter()
            .filter_map(|p| p.get("model"))
            .any(|m| m["kind"] == "person" && m["verified"] == "no")
            .then_some(())
    });
    focus_kind(&ctl, "members");

    // Kyubi asks; the request goes into `chat`, and the panel opens.
    ctl.act("members::RequestVerification", None);
    let flow = ctl.until("the outgoing verification", Duration::from_secs(60), |s| {
        latest_flow(s)
            .filter(|f| f["outgoing"] == true)
            .and_then(|f| f["ref"].as_str())
            .map(str::to_owned)
    });
    focus_kind(&ctl, "verification");
    for _ in 0..10 {
        let snapshot = ctl.snapshot();
        if verification_of(&snapshot, "acct:1").is_some_and(|v| v["selected"] == flow.as_str()) {
            break;
        }
        ctl.act("verification::SelectNext", None);
    }

    // The peer accepts; kyubi starts SAS, which the peer accepts.
    until_flow(&ctl, "the request accepted", &mut peer, &lines, |s| {
        latest_flow(s)
            .filter(|f| offers(f, "start_sas"))
            .map(|_| ())
    });
    ctl.act("verification::StartSas", None);
    let shown = until_flow(&ctl, "the emoji in the panel", &mut peer, &lines, |s| {
        latest_flow(s)
            .filter(|f| offers(f, "confirm"))
            .and_then(|f| f["emoji"].as_array())
            .filter(|e| e.len() == 7)
            .cloned()
    });
    let printed: Value = loop {
        let line = match lines.recv_timeout(VERIFY_STEP) {
            Ok(line) => line,
            Err(e) => {
                let said = peer.finish(&lines);
                panic!("the peer printed no emoji ({e}); the peer's call: {said}");
            }
        };
        if let Ok(value) = serde_json::from_str::<Value>(&line)
            && value.get("emoji").is_some()
        {
            break value;
        }
    };
    let symbols = |emoji: &[Value]| -> Vec<String> {
        emoji
            .iter()
            .filter_map(|e| e["symbol"].as_str().map(str::to_owned))
            .collect()
    };
    let theirs = printed["emoji"].as_array().cloned().unwrap_or_default();
    assert_eq!(symbols(&shown).len(), 7, "{shown:?}");
    assert_eq!(
        symbols(&shown),
        symbols(&theirs),
        "the panel shows the emoji the peer saw"
    );

    // The SAS ends `sas_done` once both sides confirmed and each has the
    // other's MAC, which is where the T1a tests stop too; the request's own
    // `done` may follow.
    ctl.act("verification::Confirm", None);
    until_flow(&ctl, "the verification done", &mut peer, &lines, |s| {
        latest_flow(s)
            .filter(|f| f["step"] == "sas_done" || f["step"] == "done")
            .map(|_| ())
    });
    let out = peer
        .0
        .take()
        .expect("the peer's call")
        .wait_with_output()
        .expect("the peer's call ends");
    let _joined = reader.join();
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
    assert!(out.status.success(), "the peer's call: {answer}");
    assert_eq!(answer["verified"], true, "{answer}");
    let _removed = std::fs::remove_dir_all(dir);
}

/// The flow `flow` of `account`'s verification panel.
fn flow_of(snapshot: &Value, account: &str, flow: &str) -> Option<Value> {
    verification_of(snapshot, account)?["flows"]
        .as_array()?
        .iter()
        .find(|f| f["ref"] == flow)
        .cloned()
}

/// Emoji as `(symbol, description)` pairs, from the snapshot's or the
/// peer's JSON.
fn emoji_pairs(emoji: &Value) -> Vec<(String, String)> {
    emoji.as_array().map_or_default(|emoji| {
        emoji
            .iter()
            .map(|e| {
                (
                    e["symbol"].as_str().unwrap_or_default().to_owned(),
                    e["description"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .collect()
    })
}

/// The verification panel through the live window accepting a request the
/// other user sent, with `kyubi-ctl peer verify` as that user (TODO.md,
/// "Encryption in the UI", R18-A). It is the other direction from
/// [`verification_with_a_peer_user_runs_through_the_panels_named_actions`],
/// where the app asks from the members view and starts SAS. `peer-b` asks `kyubi-b` to
/// verify in the seeded encrypted `cellar`, a room of the two once
/// `kyubi-b` joined it, and plays its whole side in a background call; the
/// app's side goes through the panel's named actions alone: `Accept`,
/// `AcceptSas` once the peer started SAS, `Confirm` once the panel's emoji
/// equal the ones the peer printed, each sent only once the flow offers it.
/// Both sides finish, the peer reporting the SAS done.
///
/// The setup is the T1a test's
/// (`e2ee::a_peer_user_asks_kyubi_to_verify_in_the_room_they_share`) in
/// kyubi-ctl calls. `peer cross-sign` gives `peer-b` its identity before
/// this instance first fetches its keys. matrix-sdk 0.20.0 hands an in-room
/// request to its verification machine only if it decrypts when its sync
/// brings it (Q247), so the account sends into the room first, which fetches
/// the peer's keys, the peer reads that and sends a message of its own, and
/// the panel's account shows that message decrypted before the peer asks:
/// the request then goes out under a room key the app holds.
///
/// The panel is opened by `verification::Open` before the request comes:
/// whether it opens by itself on an arriving request is open (Q251). The
/// test's name sorts it after every other test of the tier's seed that
/// uses `peer-b` or `cellar`, since the peer's identity and its
/// `m.direct` marking of `cellar` last for the seed.
#[test]
#[ignore = "needs the T1b homeserver and the automation build; run it through `just e2e`"]
fn with_the_verification_panel_a_peers_request_is_accepted_and_its_emoji_compared() {
    const ACCOUNT: &str = "acct:1";
    const ROOM: &str = "cellar";
    let fixture = fixture();
    let mut ctl = Ctl::new(&fixture);
    ctl.instance = format!("gui-verify-{}", fixture.run_id);
    let window = window_mode();
    let launched = ctl.run(&["launch", "--window", &window, "--timeout", "120"]);
    ctl.root = launched["data_root"].as_str().map(PathBuf::from);

    // The peer's identity first, then `kyubi-b` in the room the two share:
    // the kyubi-ctl test may have brought it there already.
    let signed = ctl.run(&["peer", "peer-b", "cross-sign", "--timeout", "120s"]);
    assert_eq!(signed["cross_signed"], true, "{signed}");
    let _invited = ctl.try_run(&["peer", "peer-b", "invite", ROOM, "kyubi-b"]);
    ctl.run(&["peer", "kyubi-b", "join", ROOM]);
    let b = ctl.run(&["fixture", "login", "kyubi-b", "--timeout", "90s"]);
    assert_eq!(b["account"], ACCOUNT, "{b}");
    assert_eq!(b["recovery"], "recovered", "{b}");
    ctl.run(&["wait", "account", ACCOUNT, "syncing", "--timeout", "60s"]);

    // A message each way, the peer's shown decrypted.
    open_room(&ctl, 1, ROOM, "navigator::OpenTab");
    ctl.until("the cellar's timeline", Duration::from_secs(60), |s| {
        timeline_in(s, ACCOUNT, ROOM).map(|_| ())
    });
    let ours = format!("kyubi-b before the verification {}", fixture.run_id);
    send_in(&ctl, ACCOUNT, ROOM, &ours);
    ctl.until("kyubi-b's message sent", Duration::from_secs(60), |s| {
        matches!(
            row(timeline_in(s, ACCOUNT, ROOM)?, &ours)?["state"].as_str(),
            Some("sent" | "remote")
        )
        .then_some(())
    });
    ctl.run(&["peer", "peer-b", "wait", ROOM, &ours, "--timeout", "150s"]);
    let theirs = format!("peer-b before the verification {}", fixture.run_id);
    ctl.run(&["peer", "peer-b", "send", ROOM, &theirs]);
    ctl.until("the peer's message, decrypted", VERIFY_STEP, |s| {
        row(timeline_in(s, ACCOUNT, ROOM)?, &theirs).map(|_| ())
    });

    // The panel, opened by its action before the request comes (Q251).
    ctl.act("verification::Open", Some(json!({ "account": 1 })));
    ctl.until(
        "account 1's verification panel focused",
        Duration::from_secs(30),
        |s| {
            focused_model(s)
                .filter(|m| m["kind"] == "verification" && m["account"] == ACCOUNT)
                .map(|_| ())
        },
    );
    let mut peer = ctl.spawn(&[
        "peer",
        "peer-b",
        "verify",
        ROOM,
        "kyubi-b",
        "--timeout",
        "600s",
    ]);
    let flow = ctl.until("the peer's request in the panel", VERIFY_STEP, |s| {
        verification_of(s, ACCOUNT)?["flows"]
            .as_array()?
            .iter()
            .find(|f| f["outgoing"] == false && offers(f, "accept"))
            .and_then(|f| f["ref"].as_str())
            .map(str::to_owned)
    });
    let started = flow_of(&ctl.snapshot(), ACCOUNT, &flow).expect("the flow");
    assert_eq!(started["step"], "requested", "{started}");
    assert_eq!(
        started["own_user"], false,
        "another user's request: {started}"
    );
    let key: u64 = flow
        .strip_prefix("flow:")
        .and_then(|k| k.parse().ok())
        .expect("a flow key");
    ctl.act("verification::Select", Some(json!({ "flow": key })));
    ctl.until("the request selected", Duration::from_secs(10), |s| {
        (verification_of(s, ACCOUNT)?["selected"] == flow.as_str()).then_some(())
    });
    ctl.act("verification::Accept", None);

    // The peer starts SAS once the request is accepted.
    ctl.until("the peer's SAS start", VERIFY_STEP, |s| {
        offers(&flow_of(s, ACCOUNT, &flow)?, "accept_sas").then_some(())
    });
    ctl.act("verification::AcceptSas", None);
    let shown = ctl.until("the emoji in the panel", VERIFY_STEP, |s| {
        let f = flow_of(s, ACCOUNT, &flow)?;
        (f["step"] == "emoji" && offers(&f, "confirm")).then(|| emoji_pairs(&f["emoji"]))
    });
    let peers = peer.line("the peer's emoji", VERIFY_STEP, |v| {
        v.get("emoji").map(emoji_pairs)
    });
    assert_eq!(shown.len(), 7, "seven emoji: {shown:?}");
    assert_eq!(shown, peers, "the panel shows the emoji the peer saw");
    ctl.act("verification::Confirm", None);

    // Both sides finish.
    let (ok, answer) = peer.finish(VERIFY_STEP * 2);
    assert!(ok, "the peer's side finished: {answer}");
    assert_eq!(answer["verified"], true, "{answer}");
    assert_eq!(emoji_pairs(&answer["emoji"]), shown, "{answer}");
    let ended = ctl.until("the panel's flow finished", VERIFY_STEP, |s| {
        let f = flow_of(s, ACCOUNT, &flow)?;
        matches!(f["step"].as_str(), Some("sas_done" | "done")).then_some(f)
    });
    assert_eq!(
        ended["actions"],
        json!([]),
        "nothing is offered once it ended: {ended}"
    );
    assert_eq!(ended["emoji"], json!([]), "no emoji once it ended: {ended}");
}

/// The accounts of the rail, as `(ref, acct-id, label)`, once the snapshot
/// lists `n` of them.
fn listed_accounts(snapshot: &Value, n: usize) -> Option<Vec<(String, String, String)>> {
    let accounts: Vec<(String, String, String)> = snapshot["accounts"]
        .as_array()?
        .iter()
        .map(|a| {
            (
                a["ref"].as_str().unwrap_or_default().to_owned(),
                a["id"].as_str().unwrap_or_default().to_owned(),
                a["label"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    (accounts.len() == n).then_some(accounts)
}

/// The navigator's rail, as `(ref, label)`, with the navigator opened by
/// its action.
fn rail(ctl: &Ctl) -> Vec<(String, String)> {
    ctl.act("workspace::OpenNavigator", None);
    ctl.until("the rail of two accounts", Duration::from_secs(30), |s| {
        let rail: Vec<(String, String)> = model(s, "navigator")?["rail"]
            .as_array()?
            .iter()
            .map(|r| {
                (
                    r["ref"].as_str().unwrap_or_default().to_owned(),
                    r["label"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .collect();
        (rail.len() == 2).then_some(rail)
    })
}

/// A relaunch restores the accounts (TODO.md, "Kyubi's state at rest wired
/// into the app", its live check and T1b test; accounts-and-crypto.md,
/// Restoring at startup). `kyubi-a` and `kyubi-b` log in and sync; a second
/// `launch` of the same instance quits the app and starts it again on the
/// same root, and nothing logs in after it. The new process lists both
/// accounts with the `acct-id`s and labels they had, the navigator's rail
/// shows them in the same order, and each
/// reaches `syncing` after its start delay (D11:
/// `privacy.timing.startup_delay_max_secs`, 30 seconds by default, so the
/// wait allows for it). Each then shows, in its own `general` panel, a
/// message `peer-a` sent after the relaunch.
#[test]
#[ignore = "needs the T1b homeserver and the automation build; run it through `just e2e`"]
fn with_the_window_relaunched_its_accounts_return_to_the_rail_and_sync() {
    let fixture = fixture();
    let mut ctl = Ctl::new(&fixture);
    ctl.instance = format!("gui-relaunch-{}", fixture.run_id);
    let window = window_mode();
    let first = ctl.run(&["launch", "--window", &window, "--timeout", "120"]);
    ctl.root = first["data_root"].as_str().map(PathBuf::from);
    let a = ctl.run(&["fixture", "login", "kyubi-a", "--timeout", "90s"]);
    let b = ctl.run(&["fixture", "login", "kyubi-b", "--timeout", "90s"]);
    assert_eq!(a["account"], "acct:1", "{a}");
    assert_eq!(b["account"], "acct:2", "{b}");
    ctl.run(&["wait", "account", "acct:1", "syncing", "--timeout", "60s"]);
    ctl.run(&["wait", "account", "acct:2", "syncing", "--timeout", "60s"]);
    let accounts = ctl.until("two accounts listed", Duration::from_secs(10), |s| {
        listed_accounts(s, 2)
    });
    let rail_before = rail(&ctl);

    // The relaunch: the running app is asked to quit, and a new one starts
    // on the same root.
    let second = ctl.run(&["launch", "--window", &window, "--timeout", "120"]);
    assert_eq!(second["replaced"], first["pid"], "{second}");
    assert_ne!(second["pid"], first["pid"], "{second}");
    assert_eq!(second["data_root"], first["data_root"], "{second}");
    let restored = ctl.until("the accounts restored", Duration::from_secs(60), |s| {
        listed_accounts(s, 2)
    });
    assert_eq!(restored, accounts, "the same accounts, refs and labels");
    assert_eq!(rail(&ctl), rail_before, "the same rail");
    ctl.run(&["wait", "account", "acct:1", "syncing", "--timeout", "150s"]);
    ctl.run(&["wait", "account", "acct:2", "syncing", "--timeout", "150s"]);

    // Both sync: a message sent after the relaunch reaches each panel.
    let text = format!("after the relaunch {}", fixture.run_id);
    ctl.run(&["peer", "peer-a", "send", "general", &text]);
    open_room(&ctl, 1, "general", "navigator::OpenTab");
    open_room(&ctl, 2, "general", "navigator::OpenRight");
    for account in ["acct:1", "acct:2"] {
        ctl.until(
            &format!("{account}'s general with the new message"),
            Duration::from_secs(90),
            |s| row(timeline_in(s, account, "general")?, &text).map(|_| ()),
        );
    }
}
