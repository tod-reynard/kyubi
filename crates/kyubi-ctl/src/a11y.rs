// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi-ctl a11y` (D25; testing-and-automation.md, The OS accessibility
//! channel). `dump` asks the app for GPUI's own accessibility tree, through
//! the snapshot's redaction. `find`, `press`, `focus`, `set-value`,
//! `increment` and `decrement` read and act on the operating system's tree
//! (UI Automation, AT-SPI, AX)
//! through xa11y, scoped to the app's process ID, and only in a fixture
//! automation session, because that tree carries labels in clear.
//!
//! GPUI builds its tree only after an assistive-technology client asks for
//! it (Q87), and its first answer is the root alone, so every subcommand
//! first attaches to the app's process through xa11y and waits for the
//! tree to fill.

use std::path::Path;
use std::time::{Duration, Instant};

use clap::Subcommand;
use kyubi_automation_proto::{Discovery, Request, Response};
use serde_json::{Value, json};
use xa11y::{App, AppExt as _, Element};

use crate::{Failure, call, discover, pause, unexpected};

/// The `a11y` subcommands.
#[derive(Subcommand)]
pub(crate) enum Op {
    /// GPUI's accessibility tree from the app, redacted like the snapshot
    /// unless `--unredacted` in a fixture automation session.
    Dump {
        /// Show labels and values in clear; only in a fixture automation
        /// session.
        #[arg(long)]
        unredacted: bool,
    },
    /// List the elements of the OS tree that a selector matches.
    Find {
        /// An xa11y selector (`list_item[name^="Rooms"]`), or an
        /// `accessibility_id` from kyubi's scheme (`kyubi.region.centre`),
        /// which matches the element's `AutomationId` on Windows.
        selector: String,
    },
    /// Activate the one element a selector matches (UIA Invoke, AT-SPI
    /// `click`, `AXPress`).
    Press {
        /// As for `find`.
        selector: String,
    },
    /// Move keyboard focus to the one element a selector matches.
    Focus {
        /// As for `find`.
        selector: String,
    },
    /// Set the value of the one input a selector matches (UIA
    /// `ValuePattern.SetValue`).
    SetValue {
        /// As for `find`.
        selector: String,
        /// The new value.
        text: String,
    },
    /// Step the one numeric control a selector matches up by its own step,
    /// such as a split divider (UIA `RangeValue.SetValue` of its value
    /// plus its small change, AT-SPI's `increment` action). UIA refuses
    /// it on a split divider, whose `RangeValue` AccessKit reports read-only
    /// (Q314).
    Increment {
        /// As for `find`.
        selector: String,
    },
    /// Step the one numeric control a selector matches down by its own
    /// step.
    Decrement {
        /// As for `find`.
        selector: String,
    },
}

/// How long the OS tree may take to fill after the first request.
const ATTACH_TIMEOUT: Duration = Duration::from_secs(20);

/// How many OS-tree elements show the tree has filled: more than a window,
/// its title bar and its client area.
const MIN_FILLED: usize = 5;

/// Runs one `a11y` subcommand against the instance in `root`.
pub(crate) fn run(root: &Path, op: &Op, timeout: Duration) -> Result<Value, Failure> {
    let d = discover(root)?;
    match op {
        Op::Dump { unredacted } => dump(root, &d, *unredacted, timeout),
        Op::Find { selector } => {
            let app = os_tree(root, &d, timeout)?;
            let elements = app
                .locator(&selector_for(selector)?)
                .elements()
                .map_err(|e| xa11y_failure(&e))?;
            let found: Vec<Value> = elements.iter().map(describe).collect();
            Ok(json!({ "count": found.len(), "elements": found }))
        }
        Op::Press { selector } => {
            let app = os_tree(root, &d, timeout)?;
            one(root, &app, selector, timeout)?
                .press()
                .map_err(|e| xa11y_failure(&e))?;
            Ok(json!({ "pressed": true, "selector": selector }))
        }
        Op::Focus { selector } => {
            let app = os_tree(root, &d, timeout)?;
            one(root, &app, selector, timeout)?
                .focus()
                .map_err(|e| xa11y_failure(&e))?;
            Ok(json!({ "focused": true, "selector": selector }))
        }
        Op::SetValue { selector, text } => {
            let app = os_tree(root, &d, timeout)?;
            one(root, &app, selector, timeout)?
                .set_value(text)
                .map_err(|e| xa11y_failure(&e))?;
            Ok(json!({ "set": true, "selector": selector }))
        }
        Op::Increment { selector } => {
            let app = os_tree(root, &d, timeout)?;
            one(root, &app, selector, timeout)?
                .increment()
                .map_err(|e| xa11y_failure(&e))?;
            Ok(json!({ "incremented": true, "selector": selector }))
        }
        Op::Decrement { selector } => {
            let app = os_tree(root, &d, timeout)?;
            one(root, &app, selector, timeout)?
                .decrement()
                .map_err(|e| xa11y_failure(&e))?;
            Ok(json!({ "decremented": true, "selector": selector }))
        }
    }
}

/// The one element `selector` matches, once it appears.
///
/// The action then goes to that element's own accessibility pattern
/// (Invoke, Value, `RangeValue`, Focus), not through xa11y's `Locator` actions: those
/// wait until the target is visible, and `kyubi-ctl launch` starts the
/// window minimized, where every element reports itself hidden although
/// the patterns work (Q88, 2026-12-03).
fn one(root: &Path, app: &App, selector: &str, timeout: Duration) -> Result<Element, Failure> {
    let locator = app.locator(&selector_for(selector)?);
    let started = Instant::now();
    loop {
        let mut found = match locator.elements() {
            Ok(found) => found,
            Err(xa11y::Error::SelectorNotMatched { .. }) => Vec::new(),
            Err(e) => return Err(xa11y_failure(&e)),
        };
        match found.len() {
            1 => {
                if let Some(element) = found.pop() {
                    return Ok(element);
                }
            }
            0 if started.elapsed() < timeout => {
                pause(200);
                session(root)?;
            }
            0 => {
                return Err(Failure::new(
                    1,
                    "NotFound",
                    "no element matches the selector",
                ));
            }
            n => {
                return Err(Failure::new(
                    2,
                    "Ambiguous",
                    format!("{n} elements match the selector; it must match one"),
                ));
            }
        }
    }
}

/// `dump`: attach so that GPUI builds its tree, then poll the app until
/// the tree holds more than its root.
fn dump(root: &Path, d: &Discovery, unredacted: bool, timeout: Duration) -> Result<Value, Failure> {
    // Attaching reads only the application and window nodes; nothing from
    // the OS tree is printed.
    let _app = attach(d.pid, timeout)?;
    let started = Instant::now();
    let mut last;
    loop {
        match call(root, &Request::A11yDump { unredacted }) {
            Ok(Response::A11yTree { tree, unredacted }) => {
                let nodes = node_count(&tree);
                if nodes > 1 {
                    return Ok(json!({ "nodes": nodes, "unredacted": unredacted, "tree": tree }));
                }
                last = format!("the tree holds {nodes} node");
            }
            Ok(other) => return Err(unexpected(&other)),
            Err(f) if f.kind == "A11yInactive" => last = f.message,
            Err(f) => return Err(f),
        }
        if started.elapsed() > timeout {
            return Err(Failure::new(
                1,
                "A11yInactive",
                format!("the accessibility tree did not fill in time: {last}"),
            ));
        }
        pause(200);
    }
}

fn node_count(tree: &Value) -> usize {
    tree.get("nodes")
        .and_then(Value::as_object)
        .map_or(0, serde_json::Map::len)
}

/// The OS tree of the app, after the fixture-session check and once the
/// tree has filled beyond the window.
fn os_tree(root: &Path, d: &Discovery, timeout: Duration) -> Result<App, Failure> {
    session(root)?;
    let app = attach(d.pid, timeout)?;
    // The first answer is the window alone (Q87); the tree has filled once
    // it holds more than the window and its frame.
    let every = app.locator("*");
    let started = Instant::now();
    while every.count().unwrap_or(0) < MIN_FILLED {
        if started.elapsed() > timeout {
            return Err(Failure::new(
                1,
                "A11yInactive",
                "the OS accessibility tree did not fill in time",
            ));
        }
        pause(200);
        session(root)?;
    }
    Ok(app)
}

/// The fixture-session check, which also has the app draw a frame, so the
/// OS tree shows its current state: a minimized window updates the tree
/// only when it draws (Q88). Polling loops send it again before each look,
/// because a change can take more than one frame to reach the tree.
fn session(root: &Path) -> Result<(), Failure> {
    match call(root, &Request::Session)? {
        Response::Session { fixture: true } => Ok(()),
        Response::Session { fixture: false } => Err(Failure::new(
            1,
            "NotFixtureSession",
            "the OS accessibility tree is read only in a fixture automation session",
        )),
        other => Err(unexpected(&other)),
    }
}

/// The application node of kyubi's process.
fn attach(pid: u32, timeout: Duration) -> Result<App, Failure> {
    xa11y::set_default_timeout(timeout);
    App::by_pid(pid, timeout.max(ATTACH_TIMEOUT)).map_err(|e| xa11y_failure(&e))
}

/// The xa11y selector for `text`: an `accessibility_id` from kyubi's scheme
/// becomes an `AutomationId` match on Windows; anything else is an xa11y
/// selector as given.
fn selector_for(text: &str) -> Result<String, Failure> {
    if !text.starts_with("kyubi.") {
        return Ok(text.to_owned());
    }
    if text.contains(['"', '\'', ']']) {
        return Err(Failure::new(
            2,
            "Usage",
            "an accessibility_id holds no quotes or brackets",
        ));
    }
    if cfg!(windows) {
        Ok(format!(r#"[automation_id="{text}"]"#))
    } else {
        // xa11y 0.16.2 reads no AT-SPI AccessibleId or AXIdentifier key.
        Err(Failure::new(
            2,
            "Usage",
            "accessibility_id selectors work on Windows only; select by role and name here",
        ))
    }
}

/// One element as `find` prints it.
fn describe(e: &Element) -> Value {
    let automation_id = e
        .raw
        .get("automation_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    json!({
        "role": e.role.to_snake_case(),
        "name": e.name,
        "value": e.value,
        "description": e.description,
        "accessibility_id": automation_id,
        "actions": e.actions,
        "states": e.states,
        "bounds": e.bounds,
    })
}

fn xa11y_failure(e: &xa11y::Error) -> Failure {
    let kind = match e {
        xa11y::Error::SelectorNotMatched { .. } => "NotFound",
        xa11y::Error::Timeout { .. } => "Timeout",
        xa11y::Error::InvalidSelector { .. } => "Usage",
        xa11y::Error::PermissionDenied { .. } => "PermissionDenied",
        _ => "Failed",
    };
    let code = if kind == "Usage" { 2 } else { 1 };
    Failure::new(code, kind, e.to_string())
}
