// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `fixture load`, `fixture remove` and `fixture reset`
//! ([testing-and-automation.md](../../../docs/testing-and-automation.md#test-account-control)).
//! `fixture login` is in `main.rs`.

use std::path::Path;
use std::time::Duration;

use kyubi_automation_proto::Request;
use serde_json::{Value, json};

use crate::{Cli, Failure};

/// `fixture load <scenario>`: checks that the fixture file names that
/// scenario, which `just e2e-up --scenario <scenario>` seeds, and lists its
/// users' roles and its rooms' names. Nothing here prints a credential or a
/// Matrix identifier.
pub(crate) fn load(fixture_file: Option<&Path>, scenario: &str) -> Result<Value, Failure> {
    let seeded = crate::load_fixture(fixture_file, scenario)?;
    Ok(listing(&seeded, false))
}

/// `fixture load <scenario> --seed`: seeds `e2e/scenarios/<scenario>.toml`
/// on the homeserver the fixture file at `path` names, with the
/// registration token it holds, under a new run ID, and writes the new
/// fixture over it. The harness itself is `just e2e-up`'s (on Windows it
/// runs in WSL2, out of `kyubi-ctl`'s reach), so a fixture file, of any
/// scenario, must be there. An instance launched on the old fixture then
/// finds a different run ID (`StaleFixture`), and `fixture reset` starts it
/// over. The answer is `load`'s listing with `"seeded": true`.
pub(crate) fn seed(path: &Path, scenario: &str) -> Result<Value, Failure> {
    use kyubi_e2e_peer::scenario::{self, Scenario, ScenarioError};

    let spec = Scenario::read(&scenario::scenarios_dir(), scenario).map_err(|e| match e {
        ScenarioError::BadName | ScenarioError::NoFile(_) => {
            Failure::new(2, "Usage", e.to_string())
        }
        other => Failure::new(1, "Failed", other.to_string()),
    })?;
    let running = kyubi_e2e_peer::Fixture::load(path).map_err(|e| {
        Failure::new(
            3,
            "NoHarness",
            format!("no fixture file ({e}); run `just e2e-up` first"),
        )
    })?;
    let failed = |e: ScenarioError| {
        // The step names a role or a room; the peer's error names the
        // request. Nothing deeper, which could carry a URL.
        let message = match &e {
            ScenarioError::Seed { source, .. } => format!("{e}: {source}"),
            _ => e.to_string(),
        };
        Failure::new(1, "Failed", message)
    };
    let run_id = scenario::new_run_id().map_err(failed)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| Failure::new(1, "Failed", format!("no async runtime: {e}")))?;
    let seeded = runtime
        .block_on(scenario::seed(
            &spec,
            &running.homeserver,
            &running.registration_token,
            &run_id,
        ))
        .map_err(failed)?;
    drop(runtime);
    seeded
        .write(path)
        .map_err(|e| Failure::new(1, "Failed", e.to_string()))?;
    Ok(listing(&seeded, true))
}

/// A fixture's scenario, run ID, users and rooms, by alias.
fn listing(seeded: &kyubi_e2e_peer::Fixture, fresh: bool) -> Value {
    let users: Vec<String> = seeded.users.keys().map(|r| format!("user:{r}")).collect();
    let refs = |roles: &[String]| {
        roles
            .iter()
            .map(|r| format!("user:{r}"))
            .collect::<Vec<_>>()
    };
    let rooms: Vec<Value> = seeded
        .rooms
        .iter()
        .map(|(name, room)| {
            json!({
                "ref": format!("room:{name}"),
                "encrypted": room.encrypted,
                "direct": room.direct,
                "joined": refs(&room.joined),
                "invited": refs(&room.invited),
            })
        })
        .collect();
    json!({
        "scenario": seeded.scenario,
        "run_id": seeded.run_id,
        "seeded": fresh,
        "users": users,
        "rooms": rooms,
    })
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

/// How `fixture remove` removes an account.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RemoveHow {
    /// "Forget locally" rather than "Remove account": no sign-out.
    pub(crate) forget: bool,
    /// Keep the account's settings.
    pub(crate) keep_settings: bool,
}

/// `fixture remove <account>`: removes one account, `acct:<n>` or `<n>`,
/// through the account manager's own actions, as a user does: it opens or
/// focuses the account manager (`workspace::OpenAccountManager`), selects
/// the account (`account_manager::Select`), opens the removal dialog
/// (`account_manager::RemoveAccount`, or `ForgetAccount` with `--forget`),
/// keeps the settings with `--keep-settings` (`account_removal::KeepSettings`)
/// and confirms (`account_removal::Confirm`). A fixture account is
/// throwaway, so when the dialog warns that encrypted history becomes
/// unreadable, it goes on (`account_removal::ConfirmKeyLoss`). It waits
/// until the snapshot's account says `removed`, and fails when the run
/// stops at a step. One account per call (D11).
pub(crate) fn remove(
    root: &Path,
    account: &str,
    how: RemoveHow,
    timeout: Duration,
) -> Result<Value, Failure> {
    use kyubi_automation_proto::{PanelModel, Response};

    let n: usize = account
        .strip_prefix("acct:")
        .unwrap_or(account)
        .parse()
        .ok()
        .filter(|&n| n > 0)
        .ok_or_else(|| Failure::new(2, "Usage", "remove takes an account: acct:<n> or <n>"))?;
    let reference = format!("acct:{n}");
    let snapshot = || match crate::call(root, &Request::Snapshot { unredacted: false })? {
        Response::Snapshot(snapshot) => Ok(snapshot),
        other => Err(crate::unexpected(&other)),
    };
    let state = snapshot()?
        .accounts
        .iter()
        .find(|a| a.reference == reference)
        .map(|a| a.state.clone())
        .ok_or_else(|| Failure::new(2, "Usage", "no account with that reference"))?;
    if state == "removed" {
        return Err(Failure::new(2, "Usage", "that account is already removed"));
    }
    let act = |action: &str, args: Value| -> Result<(), Failure> {
        crate::dispatched(crate::call(
            root,
            &Request::Do {
                action: action.to_owned(),
                args,
                panel: None,
            },
        )?)
        .map(|_changed| ())
    };
    act("workspace::OpenAccountManager", Value::Null)?;
    act("account_manager::Select", json!({ "account": n }))?;
    act(
        if how.forget {
            "account_manager::ForgetAccount"
        } else {
            "account_manager::RemoveAccount"
        },
        Value::Null,
    )?;
    if how.keep_settings {
        act("account_removal::KeepSettings", Value::Null)?;
    }
    act("account_removal::Confirm", Value::Null)?;
    let started = std::time::Instant::now();
    let mut key_loss_confirmed = false;
    loop {
        let now = snapshot()?;
        if now
            .accounts
            .iter()
            .any(|a| a.reference == reference && a.state == "removed")
        {
            return Ok(json!({
                "account": reference,
                "removed": true,
                "kind": if how.forget { "forget_locally" } else { "remove" },
                "keep_settings": how.keep_settings,
                "key_loss_confirmed": key_loss_confirmed,
            }));
        }
        let dialog = crate::view::panel_by_id(&now, now.focus_panel).and_then(|p| match &p.model {
            Some(PanelModel::AccountManager { removal, .. }) => removal.as_ref(),
            _ => None,
        });
        match dialog.map(|d| (d.stage.as_str(), d.step.clone())) {
            Some(("key_loss", _)) if !key_loss_confirmed => {
                key_loss_confirmed = true;
                act("account_removal::ConfirmKeyLoss", Value::Null)?;
            }
            Some(("failed", step)) => {
                return Err(Failure::new(
                    1,
                    "Failed",
                    format!(
                        "the removal stopped at {}; see the status line",
                        step.as_deref().unwrap_or("a step")
                    ),
                ));
            }
            Some(("confirm", _)) => {
                return Err(Failure::new(
                    1,
                    "Refused",
                    "the removal did not begin; see the status line",
                ));
            }
            _ => {}
        }
        if started.elapsed() > timeout {
            return Err(Failure::new(
                1,
                "Timeout",
                "the account was not removed in time; see the status line",
            ));
        }
        crate::pause(250);
    }
}

fn remove_root(root: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(root) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}
