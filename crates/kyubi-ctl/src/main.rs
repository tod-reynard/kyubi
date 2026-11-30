// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi-ctl`, the dev-only shell command that drives a development build of
//! kyubi (D25; [testing-and-automation.md](../../docs/testing-and-automation.md#subcommands)).
//!
//! Every subcommand prints exactly one ASCII-only JSON object on stdout and
//! exits with the documented code: 0 success, 1 the app refused or failed, 2 a
//! usage error, 3 no usable instance or build. This is the minimal M1 set:
//! `launch`, `actions`, `do`, `keys`, `snapshot`, `screenshot` and `shutdown`.

#![forbid(unsafe_code)]
#![warn(dead_code_pub_in_binary)]

use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use clap::{Parser, Subcommand};
use interprocess::local_socket::prelude::*;
use interprocess::local_socket::{GenericFilePath, GenericNamespaced, Stream};
use kyubi_automation_proto::{DISCOVERY_DIR, Discovery, PROTOCOL_VERSION, Request, Response};
use serde_json::{Value, json};

// Linked for later subcommands (peer, a11y); M1 does not use them yet.
use kyubi_e2e_peer as _;
use tokio as _;
use xa11y as _;

/// The sentinel an automation build's `hello` carries in its build ID, which
/// `launch` also looks for in the binary (testing-and-automation.md, Gating).
const SENTINEL: &[u8] = kyubi_automation_proto::SENTINEL.as_bytes();

/// The workspace this binary was built from; `<target>` and the worktree hash
/// derive from it, never from the current directory.
const WORKSPACE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

#[derive(Parser)]
#[command(
    name = "kyubi-ctl",
    about = "Drive a development build of kyubi from the shell"
)]
struct Cli {
    /// The fixture scenario whose root to use.
    #[arg(long, global = true, default_value = "empty")]
    fixture: String,
    /// The instance name, so that agents sharing a worktree stay apart.
    #[arg(long, global = true, default_value = "default")]
    instance: String,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Start (or restart) the automation build on the fixture's isolated root.
    Launch {
        /// The Cargo profile whose `kyubi` binary to start.
        #[arg(long, default_value = "automation-dev")]
        profile: String,
        /// Seconds to wait for the endpoint.
        #[arg(long, default_value_t = 60)]
        timeout: u64,
    },
    /// List every action with its documentation.
    Actions,
    /// Dispatch one action, with optional JSON arguments.
    Do {
        /// `namespace::Name`.
        action: String,
        /// The arguments as JSON.
        args: Option<String>,
        /// Read the arguments from a file, or `-` for stdin.
        #[arg(long)]
        args_file: Option<PathBuf>,
    },
    /// Send keystrokes through the real keymap, such as "ctrl-w v".
    Keys {
        /// The keystrokes, space-separated.
        keys: String,
    },
    /// Print the semantic snapshot: regions, groups, panels and focus.
    Snapshot,
    /// Write a PNG of the window.
    Screenshot {
        /// Where to write it; by default under `<target>/kyubi-ctl/screenshots/`.
        file: Option<PathBuf>,
    },
    /// Ask the app to quit.
    Shutdown,
}

/// A failure with its exit code and JSON error kind.
struct Failure {
    code: u8,
    kind: &'static str,
    message: String,
}

impl Failure {
    fn new(code: u8, kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            kind,
            message: message.into(),
        }
    }
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(err) => {
            let out = if err.kind() == clap::error::ErrorKind::DisplayHelp
                || err.kind() == clap::error::ErrorKind::DisplayVersion
            {
                json!({ "help": err.to_string() })
            } else {
                json!({ "error": { "kind": "Usage", "message": err.to_string() } })
            };
            emit(&out);
            return ExitCode::from(if out.get("help").is_some() { 0 } else { 2 });
        }
    };
    match run(&cli) {
        Ok(out) => {
            emit(&out);
            ExitCode::SUCCESS
        }
        Err(f) => {
            emit(&json!({ "error": { "kind": f.kind, "message": f.message } }));
            ExitCode::from(f.code)
        }
    }
}

/// Prints one JSON object as ASCII: every non-ASCII character becomes a
/// `\uXXXX` escape (a surrogate pair above U+FFFF), so no console code page
/// can damage it. Non-ASCII can only occur inside JSON strings, where the
/// escape is valid.
fn emit(value: &Value) {
    let text = value.to_string();
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            let mut units = [0u16; 2];
            for unit in c.encode_utf16(&mut units) {
                // Writing to a String cannot fail.
                let _infallible = write!(out, "\\u{unit:04x}");
            }
        }
    }
    let mut stdout = std::io::stdout().lock();
    // Nothing else is written to stdout; a failed write has no other channel.
    let _ignored = writeln!(stdout, "{out}");
}

fn run(cli: &Cli) -> Result<Value, Failure> {
    let root = instance_root(&cli.fixture, &cli.instance)?;
    match &cli.command {
        Command::Launch { profile, timeout } => {
            launch(&root, &cli.fixture, &cli.instance, profile, *timeout)
        }
        Command::Actions => match call(&root, &Request::Actions)? {
            Response::Actions { actions } => Ok(json!({ "actions": actions })),
            other => Err(unexpected(&other)),
        },
        Command::Do {
            action,
            args,
            args_file,
        } => {
            let args = read_args(args.as_deref(), args_file.as_deref())?;
            dispatched(call(&root, &Request::Do { action: action.clone(), args })?)
                .map(|changed| json!({ "dispatched": true, "action": action, "revision_changed": changed }))
        }
        Command::Keys { keys } => dispatched(call(&root, &Request::Keys { keys: keys.clone() })?)
            .map(
                |changed| json!({ "dispatched": true, "keys": keys, "revision_changed": changed }),
            ),
        Command::Snapshot => match call(&root, &Request::Snapshot)? {
            Response::Snapshot(snapshot) => serde_json::to_value(snapshot).map_err(|e| {
                Failure::new(1, "Failed", format!("could not encode the snapshot: {e}"))
            }),
            other => Err(unexpected(&other)),
        },
        Command::Screenshot { file } => screenshot(&root, file.as_deref()),
        Command::Shutdown => {
            expect_done(call(&root, &Request::Shutdown)?).map(|()| json!({ "shutdown": true }))
        }
    }
}

/// `<fixture parent>/<worktree>/<fixture>-<instance>/`, under the per-user
/// local data directory, never inside the repository.
fn instance_root(fixture: &str, instance: &str) -> Result<PathBuf, Failure> {
    let valid = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    if !valid(fixture) || !valid(instance) {
        return Err(Failure::new(
            2,
            "Usage",
            "fixture and instance names are letters, digits, '-' and '_'",
        ));
    }
    let base = directories::BaseDirs::new()
        .ok_or_else(|| Failure::new(1, "Failed", "no per-user data directory"))?;
    Ok(base
        .data_local_dir()
        .join("kyubi-ctl")
        .join("fixtures")
        .join(worktree_hash())
        .join(format!("{fixture}-{instance}")))
}

/// A short, stable hash (FNV-1a) of the workspace root this binary was built from.
fn worktree_hash() -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in WORKSPACE.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:012x}", hash & 0xffff_ffff_ffff)
}

/// The loopback port of this worktree's live homeserver, derived from the
/// worktree hash so that it is stable (testing-and-automation.md).
fn harness_port() -> u16 {
    let hash = u64::from_str_radix(&worktree_hash(), 16).unwrap_or(0);
    // 20000 to 29999; the modulo keeps it in range.
    20_000 + u16::try_from(hash % 10_000).unwrap_or(0)
}

fn target_dir() -> PathBuf {
    Path::new(WORKSPACE).join("target")
}

fn launch(
    root: &Path,
    fixture: &str,
    instance: &str,
    profile: &str,
    timeout: u64,
) -> Result<Value, Failure> {
    if fixture != "empty" {
        // Only the empty fixture exists until the e2e harness does (TODO.md,
        // Testing and automation: the end-to-end harness).
        return Err(Failure::new(
            3,
            "NoHarness",
            "no fixture file for this scenario; only `empty` exists yet",
        ));
    }
    let exe = target_dir()
        .join(profile)
        .join(format!("kyubi{}", std::env::consts::EXE_SUFFIX));
    let bytes = std::fs::read(&exe).map_err(|e| {
        Failure::new(
            3,
            "NotAutomationBuild",
            format!("no binary at the {profile} profile's path ({e}); run `just automation-build`"),
        )
    })?;
    if !bytes.windows(SENTINEL.len()).any(|w| w == SENTINEL) {
        return Err(Failure::new(
            3,
            "NotAutomationBuild",
            "the binary has no automation endpoint",
        ));
    }
    drop(bytes);

    // Relaunch: stop the instance already running on this root.
    let replaced = discover(root).ok().map(|d| {
        let pid = d.pid;
        // A stale file (its endpoint refuses the connection) has nothing to
        // wait for; a live instance is asked to quit and given time to go.
        if request_within(&d, &Request::Shutdown, Duration::from_secs(10)).is_ok() {
            wait_gone(root, pid, Duration::from_secs(10));
        }
        pid
    });

    std::fs::create_dir_all(root.join(DISCOVERY_DIR))
        .map_err(|e| Failure::new(1, "Failed", format!("could not create the root: {e}")))?;
    clear_discovery(root);
    let harness = json!({
        "run_id": "empty",
        "homeservers": [format!("http://127.0.0.1:{}", harness_port())],
    });
    std::fs::write(root.join("harness.json"), harness.to_string()).map_err(|e| {
        Failure::new(
            1,
            "Failed",
            format!("could not write the harness file: {e}"),
        )
    })?;

    // A shadow copy, so that `cargo build` can replace the built binary while
    // this one runs (Windows locks a running executable).
    let run_dir = target_dir().join("kyubi-ctl").join("run");
    std::fs::create_dir_all(&run_dir).map_err(|e| {
        Failure::new(
            1,
            "Failed",
            format!("could not create the run directory: {e}"),
        )
    })?;
    let shadow = run_dir.join(format!(
        "kyubi-{fixture}-{instance}{}",
        std::env::consts::EXE_SUFFIX
    ));
    // Windows keeps a just-exited process's executable locked for a moment, so
    // the copy over the replaced instance's shadow is retried for a few seconds.
    let mut copied = std::fs::copy(&exe, &shadow);
    for _ in 0..25 {
        if copied.is_ok() {
            break;
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "kyubi-ctl is a blocking CLI process with no executor"
        )]
        std::thread::sleep(Duration::from_millis(200));
        copied = std::fs::copy(&exe, &shadow);
    }
    copied.map_err(|e| Failure::new(1, "Failed", format!("could not copy the binary: {e}")))?;

    let stderr_path = root.join(DISCOVERY_DIR).join("launch-stderr.log");
    let stderr = std::fs::File::create(&stderr_path)
        .map_err(|e| Failure::new(1, "Failed", format!("could not create the stderr log: {e}")))?;
    let mut command = std::process::Command::new(&shadow);
    command
        .arg("--automation")
        .arg("--data-root")
        .arg(root)
        .env_remove("KYUBI_DATA_ROOT")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(stderr);
    detach(&mut command);
    let mut child = command
        .spawn()
        .map_err(|e| Failure::new(3, "CannotDetach", format!("could not start the app: {e}")))?;

    let deadline = Instant::now() + Duration::from_secs(timeout);
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            let reason = std::fs::read_to_string(&stderr_path).unwrap_or_default();
            return Err(Failure::new(
                3,
                "AppExited",
                format!("the app exited ({status}): {}", reason.trim()),
            ));
        }
        if let Ok(d) = discover(root)
            && d.pid == child.id()
            && let Ok(Response::Hello { build_id, .. }) =
                request_within(&d, &hello(&d), Duration::from_secs(10))
        {
            return Ok(json!({
                "pid": d.pid,
                "data_root": root.display().to_string(),
                "instance": instance,
                "build_id": build_id,
                "started_at": d.started_at,
                "fixture_session": true,
                "replaced": replaced,
            }));
        }
        if Instant::now() > deadline {
            return Err(Failure::new(
                1,
                "Timeout",
                "the endpoint did not answer in time",
            ));
        }
        // kyubi-ctl is a short-lived CLI, not an executor thread; polling sleeps here.
        #[expect(
            clippy::disallowed_methods,
            reason = "kyubi-ctl is a blocking CLI process with no executor"
        )]
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(windows)]
fn detach(command: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP: no console, and no ctrl-c
    // from the caller's console.
    command.creation_flags(0x0000_0008 | 0x0000_0200);
}

#[cfg(not(windows))]
fn detach(command: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

fn clear_discovery(root: &Path) {
    if let Ok(entries) = std::fs::read_dir(root.join(DISCOVERY_DIR)) {
        for entry in entries.flatten() {
            if entry.path().extension().is_some_and(|e| e == "json") {
                let _ignored = std::fs::remove_file(entry.path());
            }
        }
    }
}

fn wait_gone(root: &Path, pid: u32, within: Duration) {
    let deadline = Instant::now() + within;
    while Instant::now() < deadline {
        if !root
            .join(DISCOVERY_DIR)
            .join(format!("{pid}.json"))
            .exists()
        {
            return;
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "kyubi-ctl is a blocking CLI process with no executor"
        )]
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The newest discovery file in the root.
fn discover(root: &Path) -> Result<Discovery, Failure> {
    let dir = root.join(DISCOVERY_DIR);
    let entries = std::fs::read_dir(&dir).map_err(|e| {
        Failure::new(
            3,
            "NoInstance",
            format!("no running instance ({e}); run `kyubi-ctl launch`"),
        )
    })?;
    let mut found: Vec<Discovery> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .filter_map(|text| serde_json::from_str::<Discovery>(&text).ok())
        .collect();
    found.sort_by_key(|d| std::cmp::Reverse(d.started_at));
    found.into_iter().next().ok_or_else(|| {
        Failure::new(
            3,
            "NoInstance",
            "no running instance; run `kyubi-ctl launch`",
        )
    })
}

fn hello(d: &Discovery) -> Request {
    Request::Hello {
        token: d.token.clone(),
        protocol_version: PROTOCOL_VERSION,
    }
}

/// How long a request may take before `kyubi-ctl` gives up with `Timeout`,
/// below the two-minute limit common in agent harnesses.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// [`request`] on a worker thread, so a silent endpoint ends in a JSON
/// `Timeout` instead of a hung process. The thread is left behind on a
/// timeout and dies with the process.
fn request_within(d: &Discovery, req: &Request, within: Duration) -> Result<Response, Failure> {
    let (tx, rx) = std::sync::mpsc::channel();
    let (d, req) = (d.clone(), req.clone());
    std::thread::spawn(move || {
        let _ignored = tx.send(request(&d, &req));
    });
    rx.recv_timeout(within).unwrap_or_else(|_| {
        Err(Failure::new(
            1,
            "Timeout",
            "the endpoint did not answer in time",
        ))
    })
}

/// One connection: `hello`, then the request, then its response.
fn request(d: &Discovery, req: &Request) -> Result<Response, Failure> {
    let stream = connect(&d.endpoint)?;
    let mut reader = BufReader::new(stream);
    let send = |r: &Request, reader: &mut BufReader<Stream>| -> Result<Response, Failure> {
        let line = serde_json::to_string(r)
            .map_err(|e| Failure::new(1, "Failed", format!("could not encode the request: {e}")))?;
        let stream = reader.get_mut();
        stream
            .write_all(format!("{line}\n").as_bytes())
            .map_err(|e| {
                Failure::new(
                    3,
                    "NoInstance",
                    format!("the endpoint closed the connection: {e}"),
                )
            })?;
        let mut answer = String::new();
        reader.read_line(&mut answer).map_err(|e| {
            Failure::new(
                3,
                "NoInstance",
                format!("the endpoint closed the connection: {e}"),
            )
        })?;
        serde_json::from_str(&answer).map_err(|e| {
            Failure::new(
                1,
                "Failed",
                format!("the endpoint sent a malformed response: {e}"),
            )
        })
    };
    match send(&hello(d), &mut reader)? {
        Response::Hello { .. } => {}
        Response::Error { code, message } => return Err(app_error(code, &message)),
        other => return Err(unexpected(&other)),
    }
    if matches!(req, Request::Hello { .. }) {
        return Ok(Response::Hello {
            protocol_version: PROTOCOL_VERSION,
            build_id: d.build_id.clone(),
        });
    }
    send(req, &mut reader)
}

fn connect(endpoint: &str) -> Result<Stream, Failure> {
    let no_instance = |e: std::io::Error| {
        Failure::new(
            3,
            "NoInstance",
            format!("could not connect to the endpoint: {e}"),
        )
    };
    if let Some(ns) = endpoint.strip_prefix("ns:") {
        let name = ns.to_ns_name::<GenericNamespaced>().map_err(no_instance)?;
        Stream::connect(name).map_err(no_instance)
    } else if let Some(path) = endpoint.strip_prefix("fs:") {
        let name = path.to_fs_name::<GenericFilePath>().map_err(no_instance)?;
        Stream::connect(name).map_err(no_instance)
    } else {
        Err(Failure::new(
            3,
            "ProtocolMismatch",
            "the discovery file names an endpoint of an unknown kind",
        ))
    }
}

fn call(root: &Path, req: &Request) -> Result<Response, Failure> {
    let d = discover(root)?;
    let answer = request_within(&d, req, REQUEST_TIMEOUT).inspect_err(|f| {
        if f.kind == "NoInstance" {
            // The endpoint is gone but its file stayed (a crash skips the
            // app's own clean-up): remove the stale file.
            let _ignored =
                std::fs::remove_file(root.join(DISCOVERY_DIR).join(format!("{}.json", d.pid)));
        }
    })?;
    match answer {
        Response::Error { code, message } => Err(app_error(code, &message)),
        other => Ok(other),
    }
}

fn app_error(code: kyubi_automation_proto::ErrorCode, message: &str) -> Failure {
    use kyubi_automation_proto::ErrorCode as E;
    let (exit, kind) = match code {
        E::Unauthorized => (3, "Unauthorized"),
        E::ProtocolMismatch => (3, "ProtocolMismatch"),
        E::BadRequest => (2, "BadRequest"),
        E::UnknownAction => (1, "NotFound"),
        E::Refused => (1, "Refused"),
        E::Failed => (1, "Failed"),
    };
    Failure::new(exit, kind, message.to_owned())
}

fn unexpected(_response: &Response) -> Failure {
    Failure::new(
        1,
        "Failed",
        "the endpoint answered with an unexpected response",
    )
}

fn dispatched(response: Response) -> Result<bool, Failure> {
    match response {
        Response::Dispatched { revision_changed } => Ok(revision_changed),
        other => Err(unexpected(&other)),
    }
}

fn expect_done(response: Response) -> Result<(), Failure> {
    match response {
        Response::Done => Ok(()),
        other => Err(unexpected(&other)),
    }
}

fn read_args(inline: Option<&str>, file: Option<&Path>) -> Result<Value, Failure> {
    let text = match (inline, file) {
        (Some(_), Some(_)) => {
            return Err(Failure::new(
                2,
                "Usage",
                "give the arguments inline or with --args-file, not both",
            ));
        }
        (Some(text), None) => text.to_owned(),
        (None, Some(path)) if path == Path::new("-") => {
            std::io::read_to_string(std::io::stdin())
                .map_err(|e| Failure::new(2, "Usage", format!("could not read stdin: {e}")))?
        }
        (None, Some(path)) => std::fs::read_to_string(path).map_err(|e| {
            Failure::new(
                2,
                "Usage",
                format!("could not read the arguments file: {e}"),
            )
        })?,
        (None, None) => return Ok(Value::Null),
    };
    serde_json::from_str(&text)
        .map_err(|e| Failure::new(2, "Usage", format!("the arguments are not JSON: {e}")))
}

fn screenshot(root: &Path, file: Option<&Path>) -> Result<Value, Failure> {
    // The app writes inside its own root; kyubi-ctl moves the file.
    let name = format!(
        "{}.png",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis())
    );
    let inside = root.join(DISCOVERY_DIR).join("screenshots").join(&name);
    expect_done(call(
        root,
        &Request::Screenshot {
            path: inside.display().to_string(),
        },
    )?)?;
    let dest = match file {
        Some(path) => std::path::absolute(path)
            .map_err(|e| Failure::new(2, "Usage", format!("bad output path: {e}")))?,
        None => target_dir()
            .join("kyubi-ctl")
            .join("screenshots")
            .join(&name),
    };
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            Failure::new(
                1,
                "Failed",
                format!("could not create the output directory: {e}"),
            )
        })?;
    }
    if std::fs::rename(&inside, &dest).is_err() {
        std::fs::copy(&inside, &dest).map_err(|e| {
            Failure::new(1, "Failed", format!("could not move the screenshot: {e}"))
        })?;
        let _ignored = std::fs::remove_file(&inside);
    }
    let (width, height) = png_size(&dest).unwrap_or((0, 0));
    Ok(json!({ "path": dest.display().to_string(), "width": width, "height": height }))
}

/// The width and height from a PNG's IHDR chunk.
fn png_size(path: &Path) -> Option<(u32, u32)> {
    let bytes = std::fs::read(path).ok()?;
    let width = bytes.get(16..20)?;
    let height = bytes.get(20..24)?;
    Some((
        u32::from_be_bytes(width.try_into().ok()?),
        u32::from_be_bytes(height.try_into().ok()?),
    ))
}
