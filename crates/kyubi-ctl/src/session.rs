// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Session recordings, `replay` and the stale-build check
//! ([testing-and-automation.md](../../../docs/testing-and-automation.md#subcommands)).
//!
//! Every subcommand appends its arguments, exit code and JSON output to
//! `<target>/kyubi-ctl/sessions/<name>-<started_at>.jsonl`, named after the
//! app instance it talked to, under a lock on the file so that a background
//! call and a foreground one never interleave. The arguments are recorded
//! without the options that choose the instance, so `replay` runs them
//! against whichever instance its own options choose.

use std::io::{BufRead, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

use crate::Failure;

/// The global options that choose the instance (or turn recording off), and
/// whether each takes a value.
const INSTANCE_OPTIONS: [(&str, bool); 6] = [
    ("--fixture", true),
    ("--instance", true),
    ("--data-root", true),
    ("--fixture-file", true),
    ("--pid", true),
    ("--no-record", false),
];

/// Fields whose values differ between two runs of the same session: times,
/// counters, process IDs and paths. `replay` ignores them.
const VOLATILE: [&str; 14] = [
    "waited_ms",
    "revision",
    "data_revision",
    "frame",
    "busy",
    "pid",
    "started_at",
    "build_id",
    "replaced",
    "path",
    "data_root",
    "time_ms",
    "seq",
    "stale_build",
];

/// The file in the instance root where `launch` notes which build it started.
const LAUNCHED: &str = "launched.json";

/// Splits `args` (without the program name) into the instance options and
/// the rest, which is what a recording keeps.
pub(crate) fn split_instance_args(args: &[String]) -> (Vec<String>, Vec<String>) {
    let mut instance = Vec::new();
    let mut rest = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--" {
            rest.push(arg.clone());
            rest.extend(iter.by_ref().cloned());
            break;
        }
        let option = INSTANCE_OPTIONS.iter().find(|(name, _)| {
            arg == name
                || arg
                    .strip_prefix(name)
                    .is_some_and(|tail| tail.starts_with('='))
        });
        match option {
            Some((name, takes_value)) => {
                if *name != "--no-record" {
                    instance.push(arg.clone());
                    if *takes_value
                        && arg == name
                        && let Some(value) = iter.next()
                    {
                        instance.push(value.clone());
                    }
                }
            }
            None => rest.push(arg.clone()),
        }
    }
    (instance, rest)
}

/// Where recordings go: `<target>/kyubi-ctl/sessions/`.
pub(crate) fn sessions_dir() -> PathBuf {
    crate::target_dir().join("kyubi-ctl").join("sessions")
}

/// The recording for the instance that started at `started_at` and is
/// named `name` (`<fixture>-<instance>`, or the data root's directory name).
pub(crate) fn recording_path(name: &str, started_at: u64) -> PathBuf {
    sessions_dir().join(format!("{name}-{started_at}.jsonl"))
}

/// Appends one call to its recording, under an exclusive lock on the file.
/// A recording that cannot be written is reported on stderr and does not
/// fail the call.
pub(crate) fn record(path: &Path, args: &[String], exit: u8, output: &Value) {
    let line = json!({ "args": args, "exit": exit, "output": output }).to_string();
    let result = (|| -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Read access too: Windows' LockFileEx refuses a handle opened
        // for appending alone.
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(path)?;
        file.lock()?;
        writeln!(file, "{line}")?;
        file.unlock()
    })();
    if let Err(e) = result {
        #[expect(
            clippy::print_stderr,
            reason = "kyubi-ctl's diagnostics go to stderr; stdout holds only the JSON object"
        )]
        {
            eprintln!("kyubi-ctl: could not append to the session recording: {e}");
        }
    }
}

/// One recorded call.
struct Step {
    args: Vec<String>,
    exit: u8,
    output: Value,
}

fn read_recording(file: &Path) -> Result<Vec<Step>, Failure> {
    let usage = |what: String| Failure::new(2, "Usage", what);
    let opened = std::fs::File::open(file)
        .map_err(|e| usage(format!("could not open the recording: {e}")))?;
    let mut steps = Vec::new();
    for (at, line) in BufReader::new(opened).lines().enumerate() {
        let line = line.map_err(|e| usage(format!("could not read the recording: {e}")))?;
        if line.trim().is_empty() {
            continue;
        }
        let value: Value = serde_json::from_str(&line)
            .map_err(|e| usage(format!("line {} is not JSON: {e}", at + 1)))?;
        let args = value
            .get("args")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .ok_or_else(|| usage(format!("line {} has no args", at + 1)))?;
        let exit = value
            .get("exit")
            .and_then(Value::as_u64)
            .and_then(|e| u8::try_from(e).ok())
            .ok_or_else(|| usage(format!("line {} has no exit code", at + 1)))?;
        steps.push(Step {
            args,
            exit,
            output: value.get("output").cloned().unwrap_or(Value::Null),
        });
    }
    Ok(steps)
}

/// `value` with every volatile field removed, at any depth.
pub(crate) fn normalized(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(k, _)| !VOLATILE.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), normalized(v)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(normalized).collect()),
        other => other.clone(),
    }
}

/// `replay <file>`: runs each recorded call again, against the instance the
/// replay's own options choose, and reports per step whether the exit code
/// and the output (volatile fields aside) matched. Replayed calls are not
/// recorded again.
pub(crate) fn replay(
    file: &Path,
    stop_on_diff: bool,
    instance: &[String],
) -> Result<Value, Failure> {
    let steps = read_recording(file)?;
    let exe = std::env::current_exe()
        .map_err(|e| Failure::new(1, "Failed", format!("could not find kyubi-ctl itself: {e}")))?;
    let mut report = Vec::new();
    let mut all_matched = true;
    for (n, step) in steps.iter().enumerate() {
        if step.args.first().is_some_and(|a| a == "replay") {
            continue;
        }
        let out = Command::new(&exe)
            .args(instance)
            .arg("--no-record")
            .args(&step.args)
            .output()
            .map_err(|e| Failure::new(1, "Failed", format!("could not run step {}: {e}", n + 1)))?;
        let exit = out.status.code().unwrap_or(-1);
        let output: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
        let matched =
            exit == i32::from(step.exit) && normalized(&output) == normalized(&step.output);
        all_matched &= matched;
        let mut entry =
            json!({ "step": n + 1, "args": step.args, "matched": matched, "exit": exit });
        if !matched {
            entry["recorded_exit"] = json!(step.exit);
            entry["output"] = output;
            entry["recorded_output"] = step.output.clone();
        }
        report.push(entry);
        if !matched && stop_on_diff {
            break;
        }
    }
    if all_matched {
        Ok(json!({ "matched": true, "steps": report }))
    } else {
        Err(Failure::new(
            1,
            "ReplayMismatch",
            "a replayed step differed from the recording",
        )
        .with_detail(json!({ "steps": report })))
    }
}

/// The build-ID sidecar `just automation-build` writes beside the copy of
/// `<profile>`'s automation binary.
fn sidecar(profile: &str) -> PathBuf {
    crate::target_dir()
        .join("kyubi-ctl")
        .join("bin")
        .join(profile)
        .join("kyubi.build-id")
}

fn read_build(profile: &str) -> Option<String> {
    std::fs::read_to_string(sidecar(profile))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

/// Notes in the root which profile's binary `launch` started, that
/// binary's build ID from its sidecar, the fixture and instance the root
/// is for, which a call that found the root by scanning reads back, and
/// how the window was shown, which `fixture reset` launches with again.
pub(crate) fn note_launch(
    root: &Path,
    profile: &str,
    fixture: &str,
    instance: &str,
    started: crate::Started<'_>,
) {
    let note = json!({
        "profile": profile,
        "build": read_build(profile),
        "fixture": fixture,
        "instance": instance,
        "window": started.window,
        "reports": started.reports,
    });
    // Without the note, no later call reports a stale build; the launch
    // itself still stands.
    let _ignored = std::fs::write(root.join(LAUNCHED), note.to_string());
}

/// The fixture `launch` noted for this root, if it noted one.
pub(crate) fn launched_fixture(root: &Path) -> Option<String> {
    let text = std::fs::read_to_string(root.join(LAUNCHED)).ok()?;
    let note = serde_json::from_str::<Value>(&text).ok()?;
    note.get("fixture")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// Whether the build `launch` started in this root is no longer the one on
/// disk: `just automation-build` has written a different build ID since.
pub(crate) fn stale_build(root: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(root.join(LAUNCHED)) else {
        return false;
    };
    let Ok(note) = serde_json::from_str::<Value>(&text) else {
        return false;
    };
    let (Some(profile), Some(started)) = (
        note.get("profile").and_then(Value::as_str),
        note.get("build").and_then(Value::as_str),
    ) else {
        return false;
    };
    read_build(profile).is_some_and(|now| now != started)
}
