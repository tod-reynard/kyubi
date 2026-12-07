// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `fixture load` and `fixture reset`
//! ([testing-and-automation.md](../../../docs/testing-and-automation.md#test-account-control)).
//! `fixture login` is in `main.rs`; `fixture remove` waits on an action that
//! removes an account (TODO.md, "Removing an account").

use std::path::Path;
use std::time::Duration;

use kyubi_automation_proto::Request;
use serde_json::{Value, json};

use crate::{Cli, Failure};

/// `fixture load <scenario>`: checks that the fixture file names that
/// scenario, which `just e2e-up --scenario <scenario>` seeds, and lists its
/// users' roles and its rooms' names. Seeding itself is `just e2e-up`'s:
/// the harness homeserver runs in WSL2 on Windows, out of `kyubi-ctl`'s
/// reach. Nothing here prints a credential or a Matrix identifier.
pub(crate) fn load(fixture_file: Option<&Path>, scenario: &str) -> Result<Value, Failure> {
    let seeded = crate::load_fixture(fixture_file, scenario)?;
    let users: Vec<String> = seeded.users.keys().map(|r| format!("user:{r}")).collect();
    let rooms: Vec<Value> = seeded
        .rooms
        .iter()
        .map(|(name, room)| {
            json!({
                "ref": format!("room:{name}"),
                "encrypted": room.encrypted,
                "joined": room.joined.iter().map(|r| format!("user:{r}")).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(
        json!({ "scenario": seeded.scenario, "run_id": seeded.run_id, "users": users, "rooms": rooms }),
    )
}

/// `fixture reset`: stops this instance's kyubi, deletes its isolated root
/// (never another instance's: the root is the one `--fixture` and
/// `--instance` name, under the fixture parent) and launches it again with
/// the profile and window mode it last ran with. Peer stores live in the
/// root too, so peers log in again as new devices afterwards.
pub(crate) fn reset(cli: &Cli, root: &Path, timeout: Duration) -> Result<Value, Failure> {
    let noted = std::fs::read_to_string(root.join("launched.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let noted_str = |key: &str| {
        noted
            .as_ref()
            .and_then(|v| v.get(key).and_then(Value::as_str).map(str::to_owned))
    };
    let profile = noted_str("profile").unwrap_or_else(|| "dev".to_owned());
    // Only a mode `launch` accepts; a root noted before modes were noted
    // gets the default.
    let window = noted_str("window")
        .filter(|w| matches!(w.as_str(), "minimized" | "background" | "shown"))
        .unwrap_or_else(|| "minimized".to_owned());
    let stopped = crate::discover(root).ok().map(|d| {
        if crate::request_within(&d, &Request::Shutdown, Duration::from_secs(10)).is_ok() {
            crate::wait_gone(root, d.pid, Duration::from_secs(10));
        }
        d.pid
    });
    // Windows keeps an exited process's files locked for a moment.
    let mut removed = remove_root(root);
    for _ in 0..25 {
        if removed.is_ok() {
            break;
        }
        crate::pause(200);
        removed = remove_root(root);
    }
    removed.map_err(|e| Failure::new(1, "Failed", format!("could not delete the root: {e}")))?;
    let mut out = crate::launch(
        root,
        cli.fixture_file.as_deref(),
        crate::fixture_name(cli),
        crate::instance_name(cli),
        &profile,
        timeout.as_secs().max(1),
        &window,
    )?;
    out["reset"] = true.into();
    out["stopped"] = stopped.into();
    Ok(out)
}

fn remove_root(root: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(root) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}
