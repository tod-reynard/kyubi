// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi-ctl`, the dev-only shell command that drives a development build of
//! kyubi (D25; [testing-and-automation.md](../../docs/testing-and-automation.md#subcommands)).
//!
//! Every subcommand prints exactly one ASCII-only JSON object on stdout and
//! exits with the documented code: 0 success, 1 the app refused or failed, 2 a
//! usage error, 3 no usable instance or build. The subcommands so far:
//! `launch`, `actions`, `do`, `keys`, `type`, `snapshot`, `wait`,
//! `screenshot`, `shutdown`, `fixture login`, `peer` and `logs`.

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

// Linked for the a11y subcommands, which come later.
use xa11y as _;

/// The sentinel an automation build's `hello` carries in its build ID, which
/// `launch` also looks for in the binary (testing-and-automation.md, Gating).
const SENTINEL: &[u8] = kyubi_automation_proto::SENTINEL.as_bytes();

/// The workspace this binary was built from; `<target>` derives from it, never
/// from the current directory. The worktree hash and the live harness port
/// come from `kyubi_e2e_peer`, so every harness tool agrees on them.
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
    /// The fixture file to read instead of the live one
    /// (`<target>/e2e/fixture.json`), such as a `just e2e` run's.
    #[arg(long, global = true)]
    fixture_file: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Start (or restart) the automation build on the fixture's isolated root.
    Launch {
        /// Which automation build to start: `dev` or `automation-opt`, as
        /// `just automation-build <profile>` copied it to
        /// `<target>/kyubi-ctl/bin/<profile>/`.
        #[arg(long, default_value = "dev")]
        profile: String,
        /// Seconds to wait for the endpoint.
        #[arg(long, default_value_t = 60)]
        timeout: u64,
        /// How the window appears: `minimized` (on the taskbar, never in front;
        /// the default), `background` (shown without taking focus) or `shown`.
        /// Actions, snapshots and screenshots work in all three.
        #[arg(long, default_value = "minimized", value_parser = ["minimized", "background", "shown"])]
        window: String,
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
    /// Type text into the focused element, one keystroke per character.
    Type {
        /// The text.
        text: Option<String>,
        /// Read the text from a file, or `-` for stdin, as UTF-8.
        #[arg(long)]
        file: Option<PathBuf>,
    },
    /// Print the semantic snapshot: regions, groups, panels, focus and the
    /// panels' view models.
    Snapshot {
        /// Show display text in clear; only in a fixture automation session.
        #[arg(long)]
        unredacted: bool,
    },
    /// Wait for a condition: `idle`, or `text <text>` in the unredacted
    /// snapshot.
    Wait {
        /// `idle` or `text`.
        condition: String,
        /// The text, for `text`.
        text: Option<String>,
        /// How long to wait, with a unit: `500ms`, `30s`, `2m`.
        #[arg(long, default_value = "30s")]
        timeout: String,
    },
    /// Fixture accounts: `login <role>` adds the seeded user through the
    /// account manager's login action.
    Fixture {
        /// `login`.
        verb: String,
        /// The user's role in the fixture, such as `kyubi-a`.
        role: String,
        /// How long to wait for the account to sync, with a unit.
        #[arg(long, default_value = "60s")]
        timeout: String,
    },
    /// The log outline of the running app (D22): event names, field names
    /// and types, no values; `--show FIELD` adds that field's redacted
    /// values, in a fixture automation session only.
    Logs {
        /// Only records after this sequence number.
        #[arg(long, default_value_t = 0)]
        since: u64,
        /// Field names whose values to show.
        #[arg(long)]
        show: Vec<String>,
    },
    /// Act as a scripted peer on the harness: `<role> send <room> <text>`;
    /// `<role> wait <room> <text>` to wait until the text arrives;
    /// `<role> invite <room> <other-role>` to invite another fixture user,
    /// sharing no history; or `<role> join <room>` to join a room the user
    /// was invited to, after which the peer's device logs out.
    Peer {
        /// The peer's role in the fixture, such as `peer-a`.
        role: String,
        /// `send`, `wait`, `invite` or `join`.
        verb: String,
        /// The room's name in the fixture, such as `general`.
        room: String,
        /// The text for `send` and `wait`; the invited role for `invite`.
        text: Option<String>,
        /// How long to wait, with a unit.
        #[arg(long, default_value = "30s")]
        timeout: String,
    },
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
        Command::Launch {
            profile,
            timeout,
            window,
        } => launch(
            &root,
            cli.fixture_file.as_deref(),
            &cli.fixture,
            &cli.instance,
            profile,
            *timeout,
            window,
        ),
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
        Command::Type { text, file } => {
            let text = read_text(text.as_deref(), file.as_deref())?;
            dispatched(call(&root, &Request::Type { text })?)
                .map(|changed| json!({ "dispatched": true, "revision_changed": changed }))
        }
        Command::Wait {
            condition,
            text,
            timeout,
        } => wait(&root, condition, text.as_deref(), parse_duration(timeout)?),
        Command::Fixture {
            verb,
            role,
            timeout,
        } => fixture_login(
            &root,
            cli.fixture_file.as_deref(),
            &cli.fixture,
            verb,
            role,
            parse_duration(timeout)?,
        ),
        Command::Logs { since, show } => match call(
            &root,
            &Request::Logs {
                since: *since,
                show: show.clone(),
            },
        )? {
            Response::Logs { records } => Ok(json!({ "records": records })),
            other => Err(unexpected(&other)),
        },
        Command::Peer {
            role,
            verb,
            room,
            text,
            timeout,
        } => peer(
            cli.fixture_file.as_deref(),
            &cli.fixture,
            role,
            verb,
            room,
            text.as_deref(),
            parse_duration(timeout)?,
        ),
        Command::Snapshot { unredacted } => match call(
            &root,
            &Request::Snapshot {
                unredacted: *unredacted,
            },
        )? {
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
        .join(kyubi_e2e_peer::worktree_hash())
        .join(format!("{fixture}-{instance}")))
}

fn target_dir() -> PathBuf {
    Path::new(WORKSPACE).join("target")
}

fn launch(
    root: &Path,
    fixture_file: Option<&Path>,
    fixture: &str,
    instance: &str,
    profile: &str,
    timeout: u64,
    window: &str,
) -> Result<Value, Failure> {
    // `empty` needs no homeserver; any other scenario is the one `just
    // e2e-up` seeded, whose fixture file names the harness.
    let (run_id, homeserver) = if fixture == "empty" {
        (
            "empty".to_owned(),
            format!("http://127.0.0.1:{}", kyubi_e2e_peer::live_port()),
        )
    } else {
        let seeded = load_fixture(fixture_file, fixture)?;
        (seeded.run_id, seeded.homeserver)
    };
    if let Ok(text) = std::fs::read_to_string(root.join("harness.json"))
        && let Ok(old) = serde_json::from_str::<Value>(&text)
        && old.get("run_id").and_then(Value::as_str) != Some(run_id.as_str())
        && root.join("data").exists()
    {
        return Err(Failure::new(
            3,
            "StaleFixture",
            "the root holds accounts of an earlier seed; remove the instance root to start over",
        ));
    }
    let exe = target_dir()
        .join("kyubi-ctl")
        .join("bin")
        .join(profile)
        .join(format!("kyubi{}", std::env::consts::EXE_SUFFIX));
    let bytes = std::fs::read(&exe).map_err(|e| {
        Failure::new(
            3,
            "NotAutomationBuild",
            format!("no {profile} automation build ({e}); run `just automation-build {profile}`"),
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
    // Owner-only before anything is written inside, as the app sets it again
    // before it writes the discovery file.
    kyubi_platform::set_owner_only(&root.join(DISCOVERY_DIR)).map_err(|e| {
        Failure::new(
            1,
            "Failed",
            format!("could not restrict the automation directory: {e}"),
        )
    })?;
    clear_discovery(root);
    let harness = json!({
        "run_id": run_id,
        "homeservers": [homeserver],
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
    // Detached, with exactly its three stdio handles inherited: a child that
    // inherited this process's stdout would hold a caller's `$(...)` pipe
    // open until the app exits (kyubi-platform, D35).
    let mut child = kyubi_platform::spawn_detached(
        &shadow,
        &[
            std::ffi::OsStr::new("--automation"),
            std::ffi::OsStr::new("--data-root"),
            root.as_os_str(),
            std::ffi::OsStr::new("--window"),
            std::ffi::OsStr::new(window),
        ],
        &["KYUBI_DATA_ROOT"],
        Some(stderr),
    )
    .map_err(|e| Failure::new(3, "CannotDetach", format!("could not start the app: {e}")))?;

    let deadline = Instant::now() + Duration::from_secs(timeout);
    loop {
        if let Ok(Some(code)) = child.try_wait() {
            let reason = std::fs::read_to_string(&stderr_path).unwrap_or_default();
            return Err(Failure::new(
                3,
                "AppExited",
                format!("the app exited (exit code {code}): {}", reason.trim()),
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
        E::NotFixtureSession => (1, "NotFixtureSession"),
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

/// Parses a duration with a unit: `500ms`, `30s` or `2m`.
fn parse_duration(text: &str) -> Result<Duration, Failure> {
    let usage = || {
        Failure::new(
            2,
            "Usage",
            "a duration is a number with ms, s or m, such as 30s",
        )
    };
    let (number, unit) = text
        .find(|c: char| !c.is_ascii_digit())
        .map_or((text, ""), |at| text.split_at(at));
    let n: u64 = number.parse().map_err(|_parse| usage())?;
    match unit {
        "ms" => Ok(Duration::from_millis(n)),
        "s" => Ok(Duration::from_secs(n)),
        "m" => Ok(Duration::from_secs(n.saturating_mul(60))),
        _ => Err(usage()),
    }
}

/// The text for `type`: inline, from a file, or from stdin.
fn read_text(inline: Option<&str>, file: Option<&Path>) -> Result<String, Failure> {
    match (inline, file) {
        (Some(_), Some(_)) => Err(Failure::new(
            2,
            "Usage",
            "give the text inline or with --file, not both",
        )),
        (Some(text), None) => Ok(text.to_owned()),
        (None, Some(path)) if path == Path::new("-") => std::io::read_to_string(std::io::stdin())
            .map_err(|e| Failure::new(2, "Usage", format!("could not read stdin: {e}"))),
        (None, Some(path)) => std::fs::read_to_string(path)
            .map_err(|e| Failure::new(2, "Usage", format!("could not read the text file: {e}"))),
        (None, None) => Err(Failure::new(2, "Usage", "give the text or --file")),
    }
}

/// Sleeps between polls; kyubi-ctl is a short-lived CLI with no executor
/// on this thread.
fn pause(ms: u64) {
    #[expect(
        clippy::disallowed_methods,
        reason = "kyubi-ctl is a blocking CLI process with no executor"
    )]
    std::thread::sleep(Duration::from_millis(ms));
}

/// `wait idle`: the busy counter at zero and both revisions unchanged over
/// two polls 50 ms apart. `wait text <t>`: the text in the unredacted
/// snapshot, which needs a fixture automation session.
fn wait(
    root: &Path,
    condition: &str,
    text: Option<&str>,
    timeout: Duration,
) -> Result<Value, Failure> {
    let started = Instant::now();
    let waited =
        |started: Instant| u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    match (condition, text) {
        ("idle", None) => {
            let mut last: Option<(u64, u64)> = None;
            loop {
                if let Response::Idle {
                    busy,
                    revision,
                    data_revision,
                } = call(root, &Request::Idle)?
                {
                    if busy == 0 && last == Some((revision, data_revision)) {
                        return Ok(json!({
                            "matched": true,
                            "waited_ms": waited(started),
                            "revision": revision,
                            "data_revision": data_revision,
                        }));
                    }
                    last = (busy == 0).then_some((revision, data_revision));
                }
                if started.elapsed() > timeout {
                    return Err(Failure::new(1, "Timeout", "the app did not settle in time"));
                }
                pause(50);
            }
        }
        ("text", Some(wanted)) => loop {
            if let Response::Snapshot(snapshot) =
                call(root, &Request::Snapshot { unredacted: true })?
            {
                let found =
                    serde_json::to_value(&snapshot).is_ok_and(|v| contains_text(&v, wanted));
                if found {
                    return Ok(json!({ "matched": true, "waited_ms": waited(started) }));
                }
            }
            if started.elapsed() > timeout {
                return Err(Failure::new(
                    1,
                    "Timeout",
                    "the text did not appear in time",
                ));
            }
            pause(200);
        },
        _ => Err(Failure::new(
            2,
            "Usage",
            "wait takes `idle` or `text <text>`",
        )),
    }
}

/// Whether any string in `value` equals `wanted`.
fn contains_text(value: &Value, wanted: &str) -> bool {
    match value {
        Value::String(s) => s == wanted,
        Value::Array(items) => items.iter().any(|v| contains_text(v, wanted)),
        Value::Object(map) => map.values().any(|v| contains_text(v, wanted)),
        _ => false,
    }
}

/// The fixture file `just e2e-up` wrote for this worktree, or the one
/// `--fixture-file` names.
fn load_fixture(file: Option<&Path>, fixture: &str) -> Result<kyubi_e2e_peer::Fixture, Failure> {
    let path = file.map_or_else(
        || target_dir().join("e2e").join("fixture.json"),
        Path::to_path_buf,
    );
    let seeded = kyubi_e2e_peer::Fixture::load(&path).map_err(|e| {
        Failure::new(
            3,
            "NoHarness",
            format!("no fixture file ({e}); run `just e2e-up` first"),
        )
    })?;
    if seeded.scenario != fixture {
        return Err(Failure::new(
            3,
            "NoHarness",
            "the fixture file was seeded for another scenario; run `just e2e-up --scenario <name>`",
        ));
    }
    Ok(seeded)
}

/// `fixture login <role>`: dispatches the account manager's login action
/// with the seeded user's credentials, then waits until the account syncs.
/// Credentials go from the fixture file to the app over the owner-only
/// socket and are never printed.
fn fixture_login(
    root: &Path,
    fixture_file: Option<&Path>,
    fixture: &str,
    verb: &str,
    role: &str,
    timeout: Duration,
) -> Result<Value, Failure> {
    if verb != "login" {
        return Err(Failure::new(2, "Usage", "fixture takes `login <role>`"));
    }
    let seeded = load_fixture(fixture_file, fixture)?;
    let user = seeded
        .user(role)
        .ok_or_else(|| Failure::new(2, "Usage", "the fixture has no user with that role"))?;
    let before = match call(root, &Request::Snapshot { unredacted: false })? {
        Response::Snapshot(snapshot) => snapshot.accounts.len(),
        other => return Err(unexpected(&other)),
    };
    let args = json!({
        "homeserver": seeded.homeserver,
        "user": user.localpart,
        "password": user.password,
    });
    dispatched(call(
        root,
        &Request::Do {
            action: "account_manager::AddPassword".to_owned(),
            args,
        },
    )?)?;
    let started = Instant::now();
    loop {
        if let Response::Snapshot(snapshot) = call(root, &Request::Snapshot { unredacted: false })?
            && let Some(account) = snapshot.accounts.get(before)
            && account.state == "syncing"
        {
            return Ok(json!({
                "account": account.reference,
                "role": role,
                "state": account.state,
                "rooms": account.rooms,
            }));
        }
        if started.elapsed() > timeout {
            return Err(Failure::new(
                1,
                "Timeout",
                "the account did not reach syncing in time; see the status line",
            ));
        }
        pause(250);
    }
}

/// `peer <role> send|wait|invite|join <room> [<text>]`: a scripted
/// matrix-sdk user on the harness named in the fixture file, and nowhere
/// else.
fn peer(
    fixture_file: Option<&Path>,
    fixture: &str,
    role: &str,
    verb: &str,
    room: &str,
    text: Option<&str>,
    timeout: Duration,
) -> Result<Value, Failure> {
    let needs_text = || text.ok_or_else(|| Failure::new(2, "Usage", "this verb takes a text"));
    let seeded = load_fixture(fixture_file, fixture)?;
    let user = seeded
        .user(role)
        .ok_or_else(|| Failure::new(2, "Usage", "the fixture has no user with that role"))?;
    let target = seeded
        .room(room)
        .ok_or_else(|| Failure::new(2, "Usage", "the fixture has no room with that name"))?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| Failure::new(1, "Failed", format!("no async runtime: {e}")))?;
    let failed = |e: kyubi_e2e_peer::PeerError| Failure::new(1, "Failed", e.to_string());
    runtime.block_on(async {
        let peer = kyubi_e2e_peer::Peer::login(
            &seeded.homeserver,
            &user.localpart,
            &user.password,
            None,
        )
        .await
        .map_err(failed)?;
        peer.sync_once().await.map_err(failed)?;
        match verb {
            "send" => {
                peer.send_text(&target.room_id, needs_text()?)
                    .await
                    .map_err(failed)?;
                Ok(json!({ "peer": role, "room": format!("room:{room}"), "sent": true }))
            }
            "wait" => {
                let (_, sender) = peer
                    .wait_for_text(&target.room_id, needs_text()?, timeout)
                    .await
                    .map_err(|e| match e {
                        kyubi_e2e_peer::PeerError::Timeout(_) => {
                            Failure::new(1, "Timeout", "the text did not arrive in time")
                        }
                        other => failed(other),
                    })?;
                let from = seeded
                    .users
                    .iter()
                    .find(|(_, u)| u.user_id == sender)
                    .map_or_else(|| "user:unknown".to_owned(), |(r, _)| format!("user:{r}"));
                Ok(json!({ "peer": role, "room": format!("room:{room}"), "found": true, "from": from }))
            }
            "invite" => {
                let other = seeded
                    .user(needs_text()?)
                    .ok_or_else(|| Failure::new(2, "Usage", "the fixture has no user with that role"))?;
                peer.invite(&target.room_id, &other.user_id)
                    .await
                    .map_err(failed)?;
                Ok(json!({ "peer": role, "room": format!("room:{room}"), "invited": true }))
            }
            "join" => {
                peer.join(&target.room_id).await.map_err(failed)?;
                // The device this command logged in goes, so the user keeps
                // only the devices it had (an app's, for a kyubi role).
                peer.logout().await.map_err(failed)?;
                Ok(json!({ "peer": role, "room": format!("room:{room}"), "joined": true }))
            }
            _ => Err(Failure::new(
                2,
                "Usage",
                "peer takes `send`, `wait`, `invite` or `join`",
            )),
        }
    })
}
