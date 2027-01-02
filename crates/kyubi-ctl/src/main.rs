// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi-ctl`, the dev-only shell command that drives a development build of
//! kyubi (D25; [testing-and-automation.md](../../docs/testing-and-automation.md#subcommands)).
//!
//! Every subcommand prints exactly one ASCII-only JSON object on stdout and
//! exits with the documented code: 0 success, 1 the app refused or failed, 2 a
//! usage error, 3 no usable instance or build. The subcommands so far:
//! `launch`, `actions`, `do`, `keys`, `type`, `snapshot`, `wait`,
//! `screenshot`, `shutdown`, `fixture login`, `peer`, `logs` and `a11y`.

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
use kyubi_automation_proto::{
    DISCOVERY_DIR, Discovery, LONGEST_STALL_MS, PROTOCOL_VERSION, Reply, Request, Response, Stamp,
};
use kyubi_core::ctl::{
    AccountSeen, ActionSeen, DiscoveryFile, EnvRoot, FocusSeen, LoginSeen, RootGiven, RootRefusal,
    RootSeen, RootSource, ScanChoice,
};
use serde_json::{Value, json};

mod a11y;

/// The sentinel an automation build's `hello` carries in its build ID, which
/// `launch` also looks for in the binary (testing-and-automation.md, Gating).
const SENTINEL: &[u8] = kyubi_automation_proto::SENTINEL.as_bytes();

/// The workspace this binary was built from; `<target>` derives from it, never
/// from the current directory. The worktree hash and the live harness port
/// come from `kyubi_e2e_peer`, so every harness tool agrees on them.
mod fixture;
mod peer;
mod session;
mod settle;
mod view;

#[derive(Parser)]
#[command(
    name = "kyubi-ctl",
    about = "Drive a development build of kyubi from the shell"
)]
struct Cli {
    /// The fixture scenario whose root to use (`launch`: `empty` unless
    /// given). Without it, `--instance` or `--data-root`, a call takes
    /// `KYUBI_DATA_ROOT`, or else the one live instance under this
    /// worktree's fixture roots.
    #[arg(long, global = true)]
    fixture: Option<String>,
    /// The instance name, so that agents sharing a worktree stay apart
    /// (`default` unless given).
    #[arg(long, global = true)]
    instance: Option<String>,
    /// The process to talk to, when the chosen roots hold several.
    #[arg(long, global = true)]
    pid: Option<u32>,
    /// The fixture file to read instead of the live one
    /// (`<target>/e2e/fixture.json`), such as a `just e2e` run's.
    #[arg(long, global = true)]
    fixture_file: Option<PathBuf>,
    /// The instance's data root, given directly instead of by fixture and
    /// instance. Not for `launch`, which creates its roots itself.
    #[arg(long, global = true, conflicts_with_all = ["fixture", "instance"])]
    data_root: Option<PathBuf>,
    /// Do not append this call to the session recording (`replay` passes
    /// it to the calls it runs).
    #[arg(long, global = true, hide = true)]
    no_record: bool,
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
        /// Keep reports of freezes and panics, as a user's kyubi does
        /// (D1160). Off otherwise: a debug build on a busy machine stops
        /// for seconds, and the notice would take the status bar.
        #[arg(long)]
        reports: bool,
    },
    /// List every action: its name, documentation, argument schema, the
    /// binding that runs it from the focused element, and whether that
    /// element's path handles it now. With a name, that action alone.
    Actions {
        /// One action, `namespace::Name`.
        name: Option<String>,
        /// Only the actions the focused element's path handles now.
        #[arg(long)]
        available: bool,
        /// Only the actions whose name or documentation contains this text
        /// (ignoring case).
        #[arg(long)]
        filter: Option<String>,
    },
    /// Dispatch one action, with optional JSON arguments.
    Do {
        /// `namespace::Name`.
        action: String,
        /// The arguments as JSON.
        args: Option<String>,
        /// Read the arguments from a file, or `-` for stdin.
        #[arg(long)]
        args_file: Option<PathBuf>,
        /// Dispatch along this panel's path, as if it were focused:
        /// `panel:<view>#<id>` or the panel's ID. Refused with
        /// `NotAvailable` when that path does not handle the action.
        #[arg(long)]
        panel: Option<String>,
        #[command(flatten)]
        settle: settle::Args,
    },
    /// Send keystrokes through the real keymap, such as "ctrl-w v".
    Keys {
        /// The keystrokes, space-separated.
        keys: String,
        #[command(flatten)]
        settle: settle::Args,
    },
    /// Type text into the focused element, one keystroke per character.
    Type {
        /// The text.
        text: Option<String>,
        /// Read the text from a file, or `-` for stdin, as UTF-8.
        #[arg(long)]
        file: Option<PathBuf>,
        #[command(flatten)]
        settle: settle::Args,
    },
    /// Print the semantic snapshot: regions, groups, panels, focus and the
    /// panels' view models.
    Snapshot {
        /// Show display text in clear; only in a fixture automation session.
        #[arg(long)]
        unredacted: bool,
        /// `json` (the default), or `aria`: the tree as Playwright's ARIA
        /// snapshot text, in the `aria` field of the JSON object.
        #[arg(long, default_value = "json", value_parser = ["json", "aria"])]
        format: String,
        /// Print one panel's view model instead: `panel:<view>#<id>` or the
        /// panel's ID.
        #[arg(long)]
        panel: Option<String>,
        /// Only the semantic tree's subtree at this ref (`panel:...`,
        /// `group:...`, `dock:left`, `region:centre`).
        #[arg(long)]
        root: Option<String>,
        /// Only this many levels of the semantic tree below its root.
        #[arg(long)]
        depth: Option<usize>,
        /// One part: `tree` (the semantic tree), `layout` (regions, splits,
        /// groups and panels, without view models) or `focus` (the focused
        /// panel and group, zoom, hint mode and the dialogs waiting).
        #[arg(long, value_parser = ["tree", "layout", "focus"])]
        only: Option<String>,
    },
    /// Find the refs whose name or text contains a text (ignoring case).
    Find {
        /// The text to look for.
        text: String,
        /// Only nodes with this role, such as `option`, `article` or `panel`.
        #[arg(long)]
        role: Option<String>,
        /// Search display text in clear; only in a fixture automation session.
        #[arg(long)]
        unredacted: bool,
    },
    /// Run a session recording's calls again and report, per step, whether
    /// each matched the recording.
    Replay {
        /// The recording, a `.jsonl` file under `<target>/kyubi-ctl/sessions/`.
        file: PathBuf,
        /// Stop at the first step that differs.
        #[arg(long)]
        stop_on_diff: bool,
    },
    /// Wait for a condition: `idle`; `text <text>` or `gone <text>` in the
    /// unredacted snapshot; `focus <ref>` (a panel or `group:<id>`);
    /// `layout <text>` in the layout's ARIA text (ignoring case); `action
    /// <name>` available from the focused element; `account <ref> <state>`;
    /// or `revision <n>`, the workspace's edit revision at least n.
    Wait {
        /// `idle`, `text`, `gone`, `focus`, `layout`, `action`, `account`
        /// or `revision`.
        condition: String,
        /// The condition's arguments.
        args: Vec<String>,
        /// How long to wait, with a unit: `500ms`, `30s`, `2m`.
        #[arg(long, default_value = "30s")]
        timeout: String,
        /// For `idle`: how long the revisions must stay still, with a unit.
        #[arg(long, default_value = "50ms")]
        quiet: String,
    },
    /// Fixture accounts: `login <role>` adds the seeded user through the
    /// account manager's login action; `remove <account>` removes one
    /// through the account manager's removal dialog.
    Fixture {
        /// `login <role>`; `remove <account>`, by `acct:<n>` or `<n>`;
        /// `load <scenario>`, which checks that `just e2e-up` seeded that
        /// scenario and lists its users and rooms, or with `--seed` seeds it
        /// on the running harness; or `reset`, which stops
        /// this instance, deletes its root and launches it again.
        verb: String,
        /// The user's role in the fixture, such as `kyubi-a`, for `login`;
        /// the account, for `remove`; the scenario, for `load`.
        name: Option<String>,
        /// How long to wait for the account to sync, to be removed, or for
        /// the relaunch, with a unit.
        #[arg(long, default_value = "60s")]
        timeout: String,
        /// For `remove`: forget the account locally, without signing its
        /// device out.
        #[arg(long)]
        forget: bool,
        /// For `load`: seed the scenario on the running harness now, under a
        /// new run ID, and write the fixture file, instead of checking that
        /// it was seeded.
        #[arg(long)]
        seed: bool,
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
    /// `<role> wait <room> <text>` to wait until the text arrives; `<role>
    /// wait-file <room> <caption>` to wait for a file with that caption and
    /// download it; `<role> react <room> <text> --key <key>` to react to the
    /// message with that text; `<role> pin <room> <text>` to pin the message
    /// with that text;
    /// `<role> invite <room> <other-role>` to invite another fixture
    /// user, sharing no history; or `<role> join <room>` to join a room the
    /// user was invited to, after which the peer's device logs out; or
    /// `<role> leave <room>` to leave a room as another client of the user
    /// would, after which the peer's device logs out; or
    /// `<role> link <room> <other-room>` to send a message whose HTML links
    /// the other fixture room by its ID, as a `matrix.to` link, with the
    /// plain body `see <other-room>`; or `<role> thread <room> <text> --root
    /// <root text>` to reply with the text in the thread of the message
    /// with the root text; or `<role> verify <room> [<other-role>]` to play
    /// the peer's side of an emoji verification; or `<role> cross-sign`,
    /// with no room, to give the peer's user a cross-signing identity
    /// before another client first fetches the peer's keys; or `<role>
    /// reset-identity` to replace it with a new one. A peer keeps
    /// one device and its keys across calls, in the instance root.
    Peer {
        /// The peer's role in the fixture, such as `peer-a`.
        role: String,
        /// `send`, `wait`, `wait-file`, `react`, `pin`, `invite`, `join`, `leave`, `link`,
        /// `thread`, `name`, `verify`, `cross-sign` or `reset-identity`.
        verb: String,
        /// The room's name in the fixture, such as `general`; every verb
        /// but `cross-sign` and `reset-identity` takes one.
        room: Option<String>,
        /// The text for `send`, `wait` and `thread`; the caption, or the name
        /// of a file without one, for `wait-file`; the text of the message
        /// to react to, for `react`, or to pin, for `pin`; the invited role for
        /// `invite`; the linked room's name for `link`; the display name the
        /// peer takes in the room, for `name`; for `verify`, the role the peer
        /// asks to verify, or none to answer a request.
        text: Option<String>,
        /// The reaction's key, for `react`.
        #[arg(long, default_value = "\u{1f44d}")]
        key: String,
        /// The text of the thread's root, for `thread`.
        #[arg(long)]
        root: Option<String>,
        /// How long to wait, for the text and for a busy peer, with a unit;
        /// for `verify`, for the whole flow (give minutes: Q125).
        #[arg(long, default_value = "30s")]
        timeout: String,
    },
    /// Write a PNG of the window.
    Screenshot {
        /// Where to write it; by default under `<target>/kyubi-ctl/screenshots/`.
        file: Option<PathBuf>,
    },
    /// Block the app's window for a time, as a defect would, to try the
    /// report of a freeze (`launch --reports`). Returns once it goes on.
    Stall {
        /// For how long, with a unit; at most 30 seconds.
        time: String,
    },
    /// Ask the app to quit.
    Shutdown,
    /// The accessibility tree: `dump` from the app; `find`, `press`,
    /// `focus`, `set-value`, `increment` and `decrement` on the OS tree, in
    /// a fixture automation session only.
    A11y {
        #[command(subcommand)]
        op: a11y::Op,
        /// How long to wait for the tree and for a selector to match, with
        /// a unit; given before or after the subcommand.
        #[arg(long, global = true, default_value = "10s")]
        timeout: String,
    },
}

/// A failure with its exit code and JSON error kind.
struct Failure {
    code: u8,
    kind: &'static str,
    message: String,
    /// More fields for the error object, such as `replay`'s steps.
    detail: Option<Value>,
}

impl Failure {
    fn new(code: u8, kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            kind,
            message: message.into(),
            detail: None,
        }
    }

    fn with_detail(mut self, detail: Value) -> Self {
        self.detail = Some(detail);
        self
    }

    /// The error object the shell contract prints.
    fn to_json(&self) -> Value {
        let mut error = json!({ "kind": self.kind, "message": self.message });
        if let (Some(Value::Object(more)), Some(map)) = (&self.detail, error.as_object_mut()) {
            map.extend(more.clone());
        }
        json!({ "error": error })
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
    // `--pid` narrows every discovery in this call to that process.
    let _first = PID.set(cli.pid);
    // The instance this call talks to, for the recording and the stale-build
    // check; `launch` replaces it, `shutdown` removes it.
    let root = resolve_root(&cli).ok();
    let before = root.as_deref().and_then(|r| discover(r).ok());
    let (mut out, code) = match run(&cli) {
        Ok(out) => (out, 0),
        Err(f) => (f.to_json(), f.code),
    };
    // Every answer from the app carries where it stood: its revision and
    // frame, from the last reply this call read.
    if let Some(at) = last_stamp()
        && let Some(map) = out.as_object_mut()
    {
        map.entry("revision").or_insert(at.revision.into());
        map.entry("frame").or_insert(at.frame.into());
    }
    if let Some(root) = &root {
        if !matches!(cli.command, Command::Launch { .. })
            && out.get("error").is_none()
            && session::stale_build(root)
            && let Some(map) = out.as_object_mut()
        {
            map.insert("stale_build".to_owned(), Value::Bool(true));
        }
        if !cli.no_record
            && !matches!(cli.command, Command::Replay { .. })
            && let Some(d) = discover(root).ok().or(before)
        {
            let args: Vec<String> = std::env::args().skip(1).collect();
            let (_, args) = session::split_instance_args(&args);
            let name = root
                .file_name()
                .map_or_else(|| "root".to_owned(), |n| n.to_string_lossy().into_owned());
            session::record(
                &session::recording_path(&name, d.started_at),
                &args,
                code,
                &out,
            );
        }
    }
    emit(&out);
    ExitCode::from(code)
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

/// The `--pid` of this call, set once in `main`.
static PID: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();

/// The stamp of the last reply this call read from the app.
static STAMP: std::sync::Mutex<Option<Stamp>> = std::sync::Mutex::new(None);

fn last_stamp() -> Option<Stamp> {
    STAMP.lock().ok().and_then(|s| *s)
}

/// The instance root, in the order testing-and-automation.md (Shape)
/// gives: `--data-root` as given; the root `--fixture` and `--instance`
/// name under the per-user fixture parent (`launch` always takes this,
/// with `empty` and `default` for what is not given); `KYUBI_DATA_ROOT`
/// (D26); and with none of them, the one live instance under this
/// worktree's fixture roots, or `AmbiguousInstance` naming the candidates.
/// Which of them applies is the core's `root_source` (CT-1): this reports
/// what the call gives and reads the root it names.
fn resolve_root(cli: &Cli) -> Result<PathBuf, Failure> {
    let variable = std::env::var_os("KYUBI_DATA_ROOT");
    let environment = match &variable {
        None => EnvRoot::Unset,
        Some(value) if value.is_empty() => EnvRoot::Empty,
        Some(_) => EnvRoot::Value,
    };
    let given = RootGiven {
        data_root: cli.data_root.is_some(),
        fixture: cli.fixture.is_some(),
        instance: cli.instance.is_some(),
        launch: matches!(cli.command, Command::Launch { .. }),
        environment,
    };
    let lost = || Failure::new(1, "Failed", "the root's source gave no path");
    match kyubi_core::ctl::root_source(given) {
        Err(RootRefusal::DataRootWithName) => Err(Failure::new(
            2,
            "Usage",
            "give --data-root, or --fixture and --instance, not both",
        )),
        Err(RootRefusal::LaunchWithDataRoot) => Err(Failure::new(
            2,
            "Usage",
            "launch creates its roots under the fixture parent; give --fixture and --instance",
        )),
        Ok(RootSource::DataRoot) => std::path::absolute(cli.data_root.as_ref().ok_or_else(lost)?)
            .map_err(|e| Failure::new(2, "Usage", format!("bad data root: {e}"))),
        Ok(RootSource::Named) => instance_root(fixture_name(cli), instance_name(cli)),
        Ok(RootSource::Environment) => {
            std::path::absolute(PathBuf::from(variable.ok_or_else(lost)?))
                .map_err(|e| Failure::new(2, "Usage", format!("bad KYUBI_DATA_ROOT: {e}")))
        }
        Ok(RootSource::Scan) => scan_roots(),
    }
}

/// The fixture `--fixture` names, or `empty`.
fn fixture_name(cli: &Cli) -> &str {
    cli.fixture.as_deref().unwrap_or("empty")
}

/// The instance `--instance` names, or `default`.
fn instance_name(cli: &Cli) -> &str {
    cli.instance.as_deref().unwrap_or("default")
}

/// The scenario a call works with: `--fixture`, or the one `launch` noted
/// in the root, or `empty`.
fn scenario(cli: &Cli, root: &Path) -> String {
    cli.fixture
        .clone()
        .or_else(|| session::launched_fixture(root))
        .unwrap_or_else(|| "empty".to_owned())
}

/// The bare scan: the roots under this worktree's fixture parent whose
/// instance answers `hello` (and is `--pid`'s process, when given). One is
/// the root; none is `NoInstance`; several are `AmbiguousInstance`. What
/// the scan chooses is the core's `scan_choice` (CT-3): this reports what
/// it found at each root, in the roots' sorted order.
fn scan_roots() -> Result<PathBuf, Failure> {
    let parent = instance_root("empty", "default")?
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| Failure::new(1, "Failed", "no fixture parent"))?;
    let mut roots: Vec<PathBuf> = std::fs::read_dir(&parent)
        .map_or_default(|entries| entries.flatten().map(|e| e.path()).collect());
    roots.sort();
    let seen: Vec<RootSeen> = roots
        .iter()
        .map(|root| {
            discover(root).map_or(RootSeen::NoDiscovery, |d| {
                if request_within(&d, &hello(&d), Duration::from_secs(3)).is_ok() {
                    RootSeen::Answered
                } else {
                    RootSeen::Silent
                }
            })
        })
        .collect();
    let scan = kyubi_core::ctl::scan_choice(&seen);
    match scan.choice {
        ScanChoice::NoInstance => Err(Failure::new(
            3,
            "NoInstance",
            "no live instance under this worktree's fixture roots; run `kyubi-ctl launch`",
        )),
        ScanChoice::Use(at) => roots
            .into_iter()
            .nth(at)
            .ok_or_else(|| Failure::new(1, "Failed", "the scan chose a root it was not given")),
        ScanChoice::AmbiguousInstance => {
            let candidates: Vec<String> = scan
                .live
                .iter()
                .filter_map(|&at| roots.get(at))
                .filter_map(|r| r.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .collect();
            Err(Failure::new(
                3,
                "AmbiguousInstance",
                "several live instances; choose one with --fixture and --instance, \
                 --data-root or --pid",
            )
            .with_detail(json!({ "candidates": candidates })))
        }
    }
}

fn run(cli: &Cli) -> Result<Value, Failure> {
    // Resolved only by the subcommands that talk to an instance: `fixture
    // load` and `replay` choose none themselves.
    let root = || resolve_root(cli);
    match &cli.command {
        // `root_source` refuses `--data-root` with `launch` (CT-1).
        Command::Launch {
            profile,
            timeout,
            window,
            reports,
        } => launch(
            &root()?,
            cli.fixture_file.as_deref(),
            fixture_name(cli),
            instance_name(cli),
            profile,
            *timeout,
            Started {
                window,
                reports: *reports,
            },
        ),
        Command::Actions {
            name,
            available,
            filter,
        } => actions(&root()?, name.as_deref(), *available, filter.as_deref()),
        Command::Do {
            action,
            args,
            args_file,
            panel,
            settle,
        } => {
            let root = root()?;
            let args = read_args(args.as_deref(), args_file.as_deref())?;
            let panel = match panel {
                None => None,
                Some(wanted) => {
                    let snap = view::fetch_snapshot(&root, false)?;
                    let found = view::find_panel(&snap, wanted).ok_or_else(|| {
                        Failure::new(1, "NotFound", "no panel with that ref in the layout")
                    })?;
                    Some(found.id)
                }
            };
            let request = Request::Do {
                action: action.clone(),
                args,
                panel,
            };
            settle.run(&root, &request, json!({ "action": action }))
        }
        Command::Keys { keys, settle } => settle.run(
            &root()?,
            &Request::Keys { keys: keys.clone() },
            json!({ "keys": keys }),
        ),
        Command::Type { text, file, settle } => {
            let text = read_text(text.as_deref(), file.as_deref())?;
            settle.run(&root()?, &Request::Type { text }, json!({}))
        }
        Command::Wait {
            condition,
            args,
            timeout,
            quiet,
        } => wait(
            &root()?,
            condition,
            args,
            parse_duration(timeout)?,
            parse_duration(quiet)?,
        ),
        Command::Fixture {
            verb,
            name,
            timeout,
            forget,
            seed,
        } => match (verb.as_str(), name.as_deref()) {
            ("remove", Some(account)) => {
                fixture::remove(&root()?, account, *forget, parse_duration(timeout)?)
            }
            ("login", Some(role)) => {
                let root = root()?;
                fixture_login(
                    &root,
                    cli.fixture_file.as_deref(),
                    &scenario(cli, &root),
                    verb,
                    role,
                    parse_duration(timeout)?,
                )
            }
            ("load", Some(scenario)) if *seed => {
                fixture::seed(&fixture_path(cli.fixture_file.as_deref()), scenario)
            }
            ("load", Some(scenario)) => fixture::load(cli.fixture_file.as_deref(), scenario),
            ("reset", None) if cli.data_root.is_none() => {
                fixture::reset(cli, &root()?, parse_duration(timeout)?)
            }
            ("reset", None) => Err(Failure::new(
                2,
                "Usage",
                "reset deletes only roots launch created; give --fixture and --instance",
            )),
            _ => Err(Failure::new(
                2,
                "Usage",
                "fixture takes `login <role>`, `remove <account>`, `load <scenario>` or `reset`",
            )),
        },
        Command::Logs { since, show } => match call(
            &root()?,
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
            key,
            root: thread_root,
            timeout,
        } => {
            let root = root()?;
            peer::run(
                &root,
                cli.fixture_file.as_deref(),
                &scenario(cli, &root),
                &peer::Call {
                    role,
                    verb,
                    room: room.as_deref(),
                    text: text.as_deref(),
                    key,
                    root: thread_root.as_deref(),
                },
                parse_duration(timeout)?,
            )
        }
        Command::Snapshot {
            unredacted,
            format,
            panel,
            root: subtree,
            depth,
            only,
        } => view::snapshot(
            &root()?,
            *unredacted,
            format,
            panel.as_deref(),
            &view::Narrow {
                root: subtree.as_deref(),
                depth: *depth,
                only: only.as_deref(),
            },
        ),
        Command::Find {
            text,
            role,
            unredacted,
        } => {
            let snap = view::fetch_snapshot(&root()?, *unredacted)?;
            let matches = view::find(&view::tree(&snap), text, role.as_deref());
            Ok(json!({ "matches": matches, "unredacted": snap.unredacted }))
        }
        Command::Replay { file, stop_on_diff } => {
            let args: Vec<String> = std::env::args().skip(1).collect();
            let (instance, _) = session::split_instance_args(&args);
            session::replay(file, *stop_on_diff, &instance)
        }
        Command::Screenshot { file } => screenshot(&root()?, file.as_deref()),
        Command::Stall { time } => stall(&root()?, parse_duration(time)?),
        Command::Shutdown => {
            expect_done(call(&root()?, &Request::Shutdown)?).map(|()| json!({ "shutdown": true }))
        }
        Command::A11y { op, timeout } => a11y::run(&root()?, op, parse_duration(timeout)?),
    }
}

/// `stall`: blocks the app's main thread for `time`.
fn stall(root: &Path, time: Duration) -> Result<Value, Failure> {
    let ms = u32::try_from(time.as_millis())
        .ok()
        .filter(|ms| *ms <= LONGEST_STALL_MS)
        .ok_or_else(|| Failure::new(2, "Usage", "give a time of at most 30 seconds"))?;
    let d = discover(root)?;
    let within = time.saturating_add(REQUEST_TIMEOUT);
    match request_within(&d, &Request::Stall { ms }, within)? {
        Response::Error { code, message } => Err(app_error(code, &message)),
        other => expect_done(other).map(|()| json!({ "stalled_ms": ms })),
    }
}

/// `actions`: every action as the focused element sees it, or the one
/// named, narrowed to the available ones and to a text in the name or
/// documentation.
fn actions(
    root: &Path,
    name: Option<&str>,
    available: bool,
    filter: Option<&str>,
) -> Result<Value, Failure> {
    let Response::Actions { actions } = call(root, &Request::Actions)? else {
        return Err(Failure::new(
            1,
            "Failed",
            "the endpoint answered with an unexpected response",
        ));
    };
    if let Some(name) = name {
        let found = actions
            .into_iter()
            .find(|a| a.name == name)
            .ok_or_else(|| Failure::new(1, "NotFound", "no action has that name"))?;
        return Ok(json!({ "action": found }));
    }
    let wanted = filter.map(str::to_lowercase);
    let kept: Vec<_> = actions
        .into_iter()
        .filter(|a| !available || a.available)
        .filter(|a| {
            wanted.as_deref().is_none_or(|w| {
                a.name.to_lowercase().contains(w)
                    || a.doc
                        .as_deref()
                        .is_some_and(|d| d.to_lowercase().contains(w))
            })
        })
        .collect();
    Ok(json!({ "actions": kept }))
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

/// The worktree's `target/`, found from where this binary runs
/// ([`kyubi_e2e_peer::workspace_root`]), so a build fetched from CI uses
/// the worktree it was installed in.
fn target_dir() -> PathBuf {
    kyubi_e2e_peer::workspace_root().join("target")
}

/// How `launch` starts the app, and `fixture reset` starts it again.
#[derive(Clone, Copy)]
struct Started<'a> {
    /// `--window`.
    window: &'a str,
    /// `--reports`.
    reports: bool,
}

/// Copies a built program to where an instance runs it. A copy that already
/// holds this build is used as it is: Windows keeps a just-exited process's
/// executable locked for a moment, and a relaunch of the same build
/// (`fixture reset`, then a replayed `launch`) has nothing to copy. Otherwise
/// the copy is retried for a few seconds.
fn copy_program(from: &Path, to: &Path) -> Result<(), Failure> {
    let failed =
        |e: std::io::Error| Failure::new(1, "Failed", format!("could not copy the binary: {e}"));
    let bytes = std::fs::read(from).map_err(failed)?;
    if std::fs::read(to).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    drop(bytes);
    let mut copied = std::fs::copy(from, to);
    for _ in 0..50 {
        if copied.is_ok() {
            break;
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "kyubi-ctl is a blocking CLI process with no executor"
        )]
        std::thread::sleep(Duration::from_millis(200));
        copied = std::fs::copy(from, to);
    }
    copied.map(drop).map_err(failed)
}

fn launch(
    root: &Path,
    fixture_file: Option<&Path>,
    fixture: &str,
    instance: &str,
    profile: &str,
    timeout: u64,
    started: Started<'_>,
) -> Result<Value, Failure> {
    let Started { window, reports } = started;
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
    drop(bytes);
    copy_program(&exe, &shadow)?;
    // The app starts them from its own directory, under these names (D850,
    // D851). A build made before there was one has none.
    for program in ["kyubi-decoder", "kyubi-player"] {
        let program = format!("{program}{}", std::env::consts::EXE_SUFFIX);
        let built = exe.with_file_name(&program);
        if built.exists() {
            copy_program(&built, &run_dir.join(&program))?;
        }
    }

    // On Windows a report names the program's functions from the symbols
    // beside it (D1160), under the name that the build gave them. Without
    // them, or where another instance holds the earlier ones open, the
    // report has offsets alone.
    let symbols = exe.with_file_name("kyubi.pdb");
    if reports && symbols.exists() {
        let _offsets = std::fs::copy(&symbols, run_dir.join("kyubi.pdb"));
    }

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
            std::ffi::OsStr::new("--set"),
            std::ffi::OsStr::new(if reports {
                "advanced.logs.reports=true"
            } else {
                "advanced.logs.reports=false"
            }),
        ],
        &["KYUBI_DATA_ROOT"],
        Some(stderr),
    )
    .map_err(|e| Failure::new(3, "CannotDetach", format!("could not start the app: {e}")))?;
    session::note_launch(root, profile, fixture, instance, started);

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

/// Waits until the instance that was asked to quit is gone: its discovery
/// file, which it removes first, and then its hold on the data directory,
/// which it keeps until its accounts have stopped (D790).
fn wait_gone(root: &Path, pid: u32, within: Duration) {
    let deadline = Instant::now() + within;
    while Instant::now() < deadline {
        if !root
            .join(DISCOVERY_DIR)
            .join(format!("{pid}.json"))
            .exists()
            && !runs_at(root)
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

/// Whether a kyubi holds the root's data directory (D790). One whose lock
/// cannot be read counts as running, so nothing is taken from it; its
/// endpoint then says whether it answers.
fn runs_at(root: &Path) -> bool {
    kyubi_platform::runs_on(&root.join(kyubi_core::dirs::DATA_DIR)).unwrap_or(true)
}

/// The newest discovery file in the root, of `--pid`'s process when given:
/// the core's `discovery_choice` (CT-2) over the files read. Where no kyubi
/// holds the root, those files were left by one that crashed, and are
/// removed.
fn discover(root: &Path) -> Result<Discovery, Failure> {
    let pid = PID.get().copied().flatten();
    let dir = root.join(DISCOVERY_DIR);
    let entries = std::fs::read_dir(&dir).map_err(|e| no_root(root, &e))?;
    let (paths, mut found): (Vec<PathBuf>, Vec<Discovery>) = entries
        .flatten()
        .map(|e| e.path())
        .filter(|path| path.extension().is_some_and(|x| x == "json"))
        .filter_map(|path| {
            let text = std::fs::read_to_string(&path).ok()?;
            Some((path, serde_json::from_str::<Discovery>(&text).ok()?))
        })
        .unzip();
    // Asked after the files were read: an app holds the root before it
    // writes its file, so with the root free all of these are stale.
    if !found.is_empty() && !runs_at(root) {
        for path in &paths {
            let _another_call_may_have = std::fs::remove_file(path);
        }
        found.clear();
    }
    let files: Vec<DiscoveryFile> = found
        .iter()
        .map(|d| DiscoveryFile {
            pid: d.pid,
            started_at: d.started_at,
        })
        .collect();
    let chosen = kyubi_core::ctl::discovery_choice(&files, pid);
    chosen
        .and_then(|at| found.into_iter().nth(at))
        .ok_or_else(|| {
            Failure::new(
                3,
                "NoInstance",
                "no running instance; run `kyubi-ctl launch`",
            )
        })
}

/// The failure for a root whose automation directory cannot be read. No
/// instance was ever launched there: the call names another root than the
/// one `launch` used (another `--fixture` or `--instance`, a relative
/// `--data-root` from another directory, or a `kyubi-ctl` built in another
/// worktree). The message names the root and the roots beside it that have
/// a discovery file, so the caller can see which one it meant.
fn no_root(root: &Path, error: &std::io::Error) -> Failure {
    let name = root
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let mut message = format!(
        "no instance was launched at the root `{name}` (its automation directory: {error}); \
         run `kyubi-ctl launch` with the same --fixture and --instance, or name the root \
         the instance runs at"
    );
    let others = roots_beside(root);
    if !others.is_empty() {
        let _infallible = write!(
            message,
            "; roots beside it with a discovery file: {}",
            others.join(", ")
        );
    }
    Failure::new(3, "NoInstance", message)
}

/// The names of the directories beside `root` whose automation directory
/// holds a discovery file, sorted.
fn roots_beside(root: &Path) -> Vec<String> {
    let Some(parent) = root.parent() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut out: Vec<String> = entries
        .flatten()
        .filter(|e| e.path() != root)
        .filter(|e| {
            std::fs::read_dir(e.path().join(DISCOVERY_DIR)).is_ok_and(|files| {
                files
                    .flatten()
                    .any(|f| f.path().extension().is_some_and(|x| x == "json"))
            })
        })
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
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
        let reply: Reply = serde_json::from_str(&answer).map_err(|e| {
            Failure::new(
                1,
                "Failed",
                format!("the endpoint sent a malformed response: {e}"),
            )
        })?;
        if let Some(at) = reply.at
            && let Ok(mut last) = STAMP.lock()
        {
            *last = Some(at);
        }
        Ok(reply.response)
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
        E::A11yInactive => (1, "A11yInactive"),
        E::NotAvailable => (1, "NotAvailable"),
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

/// `wait <condition> <args>` (testing-and-automation.md, Subcommands):
/// `idle` is the idle engine (`settle`): the busy counter at zero and both
/// revisions still for the quiet period, each observed after a frame. The
/// others poll the app until their condition holds: `text <t>` and `gone
/// <t>` in the unredacted snapshot, which needs a fixture automation
/// session; `focus <ref>`, the focused panel or `group:<id>`; `layout <t>`,
/// the layout part's ARIA text containing it (ignoring case); `action
/// <name>`, available from the focused element; `account <ref> <state>`;
/// and `revision <n>`, the workspace's edit revision at least n. Prints
/// `{matched, waited_ms}`, and `main` adds the revision and frame.
fn wait(
    root: &Path,
    condition: &str,
    args: &[String],
    timeout: Duration,
    quiet: Duration,
) -> Result<Value, Failure> {
    let started = Instant::now();
    let waited =
        |started: Instant| u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let usage = || {
        Failure::new(
            2,
            "Usage",
            "wait takes `idle`, `text <text>`, `gone <text>`, `focus <ref>`, `layout <text>`, \
             `action <name>`, `account <ref> <state>` or `revision <n>`",
        )
    };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let check: Box<dyn Fn() -> Result<bool, Failure> + '_> = match (condition, args.as_slice()) {
        ("idle", []) => {
            return match settle::until_idle(root, quiet, timeout)? {
                Some(s) => Ok(json!({
                    "matched": true,
                    "waited_ms": s.waited_ms,
                    "revision": s.revision,
                    "data_revision": s.data_revision,
                })),
                None => Err(Failure::new(1, "Timeout", "the app did not settle in time")),
            };
        }
        // Each condition is the core's (CT-4 to CT-9); an arm reads the
        // app's answer and passes what it read.
        ("text" | "gone", [wanted]) => {
            let present = condition == "text";
            let wanted = (*wanted).to_owned();
            Box::new(move || {
                let snapshot = view::fetch_snapshot(root, true)?;
                let value = serde_json::to_value(&snapshot).unwrap_or(Value::Null);
                let mut strings = Vec::new();
                strings_in(&value, &mut strings);
                Ok(if present {
                    kyubi_core::ctl::text_present(&strings, wanted.as_bytes())
                } else {
                    kyubi_core::ctl::text_gone(&strings, wanted.as_bytes())
                })
            })
        }
        ("focus", [wanted]) => {
            let wanted = (*wanted).to_owned();
            Box::new(move || {
                let snapshot = view::fetch_snapshot(root, false)?;
                let seen = FocusSeen {
                    group: snapshot.focus_group.as_bytes(),
                    panel: snapshot.focus_panel,
                    view: view::panel_by_id(&snapshot, snapshot.focus_panel)
                        .map(|p| p.view.as_bytes()),
                };
                Ok(kyubi_core::ctl::focus_matches(
                    seen,
                    view::focus_ref(&wanted),
                ))
            })
        }
        ("layout", [wanted]) => {
            let wanted = wanted.to_lowercase();
            Box::new(move || {
                let snapshot = view::fetch_snapshot(root, false)?;
                let text = view::aria(&view::layout_tree(&snapshot)).to_lowercase();
                Ok(kyubi_core::ctl::text_contains(
                    text.as_bytes(),
                    wanted.as_bytes(),
                ))
            })
        }
        ("action", [name]) => {
            let name = (*name).to_owned();
            Box::new(move || match call(root, &Request::Actions)? {
                Response::Actions { actions } => {
                    let seen: Vec<ActionSeen<'_>> = actions
                        .iter()
                        .map(|a| ActionSeen {
                            name: a.name.as_bytes(),
                            available: a.available,
                        })
                        .collect();
                    Ok(kyubi_core::ctl::action_available(&seen, name.as_bytes()))
                }
                other => Err(unexpected(&other)),
            })
        }
        ("account", [account, state]) => {
            let account = (*account).to_owned();
            let state = (*state).to_owned();
            Box::new(move || {
                let snapshot = view::fetch_snapshot(root, false)?;
                let seen: Vec<AccountSeen<'_>> = snapshot
                    .accounts
                    .iter()
                    .map(|a| AccountSeen {
                        reference: a.reference.as_bytes(),
                        state: a.state.as_bytes(),
                    })
                    .collect();
                Ok(kyubi_core::ctl::account_in_state(
                    &seen,
                    account.as_bytes(),
                    state.as_bytes(),
                ))
            })
        }
        ("revision", [n]) => {
            let n: u64 = n.parse().map_err(|_parse| usage())?;
            Box::new(move || match call(root, &Request::Idle)? {
                Response::Idle { revision, .. } => {
                    Ok(kyubi_core::ctl::revision_reached(revision, n))
                }
                other => Err(unexpected(&other)),
            })
        }
        _ => return Err(usage()),
    };
    loop {
        if check()? {
            return Ok(json!({ "matched": true, "waited_ms": waited(started) }));
        }
        if started.elapsed() > timeout {
            return Err(Failure::new(
                1,
                "Timeout",
                format!("`wait {condition}` did not match in time"),
            ));
        }
        pause(200);
    }
}

/// Every string in `value`, at any depth, as its bytes: what `wait text`
/// and `wait gone` compare with.
fn strings_in<'a>(value: &'a Value, out: &mut Vec<&'a [u8]>) {
    match value {
        Value::String(s) => out.push(s.as_bytes()),
        Value::Array(items) => items.iter().for_each(|v| strings_in(v, out)),
        Value::Object(map) => map.values().for_each(|v| strings_in(v, out)),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// The fixture file `just e2e-up` wrote for this worktree, or the one
/// `--fixture-file` names.
fn fixture_path(file: Option<&Path>) -> PathBuf {
    file.map_or_else(
        || target_dir().join("e2e").join("fixture.json"),
        Path::to_path_buf,
    )
}

/// The fixture in [`fixture_path`], which must be seeded for `fixture`.
fn load_fixture(file: Option<&Path>, fixture: &str) -> Result<kyubi_e2e_peer::Fixture, Failure> {
    let path = fixture_path(file);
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

/// The file in an instance's root that records, for each fixture user
/// `fixture login` logged in there, the `acct-id` of its account.
const LOGINS_FILE: &str = "fixture-logins.json";

/// The record of `root`'s logins: each seeded user's localpart (role and
/// run ID) with its account's `acct-id`. Empty when there is none.
fn read_logins(root: &Path) -> serde_json::Map<String, Value> {
    std::fs::read(root.join(LOGINS_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Records that `localpart`'s account in `root` is `id`.
fn record_login(root: &Path, localpart: &str, id: &str) -> Result<(), Failure> {
    let mut logins = read_logins(root);
    logins.insert(localpart.to_owned(), Value::String(id.to_owned()));
    let text = serde_json::to_vec_pretty(&logins)
        .map_err(|e| Failure::new(1, "Failed", format!("the login record: {e}")))?;
    std::fs::write(root.join(LOGINS_FILE), text)
        .map_err(|e| Failure::new(1, "Failed", format!("the login record: {e}")))
}

/// A snapshot's accounts as the core's `login_known` and `login_made`
/// read them (CT-13, CT-14): each one's `acct-id` and state, in the
/// snapshot's order, so the place either answers is a place in `accounts`.
fn login_seen(accounts: &[kyubi_automation_proto::AccountSnapshot]) -> Vec<LoginSeen<'_>> {
    accounts
        .iter()
        .map(|a| LoginSeen {
            id: a.id.as_bytes(),
            state: a.state.as_bytes(),
        })
        .collect()
}

/// Waits until the snapshot shows `reference` syncing, as `wait account`
/// does (CT-6), and answers it as `fixture login` does.
fn wait_syncing(
    root: &Path,
    reference: &str,
    role: &str,
    timeout: Duration,
) -> Result<Value, Failure> {
    let started = Instant::now();
    loop {
        let snapshot = view::fetch_snapshot(root, false)?;
        let seen: Vec<AccountSeen<'_>> = snapshot
            .accounts
            .iter()
            .map(|a| AccountSeen {
                reference: a.reference.as_bytes(),
                state: a.state.as_bytes(),
            })
            .collect();
        if kyubi_core::ctl::account_in_state(&seen, reference.as_bytes(), b"syncing") {
            let rooms = snapshot
                .accounts
                .iter()
                .find(|a| a.reference == reference)
                .map_or(0, |a| a.rooms);
            return Ok(json!({
                "account": reference,
                "role": role,
                "state": "syncing",
                "rooms": rooms,
                "existing": true,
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

/// `fixture login <role>`: dispatches the account manager's login action
/// with the seeded user's credentials, then waits until the account syncs.
/// Where the fixture holds the user's recovery key (the users kyubi logs in
/// to), it then dispatches `account_manager::Recover` with it and waits
/// until the account's device has recovered, so the instance is a device
/// the user's identity signed and sends encrypted. Credentials go from the
/// fixture file to the app over the owner-only socket and are never
/// printed.
///
/// A user this root's record names finds its account again, by its
/// `acct-id`, when the app lists it and it is not removed: a relaunch
/// restores the accounts of the registry, so a second login would add a
/// second device of the same user. It then only waits until the account
/// syncs, and answers `"existing": true`.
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
    // A relaunched app lists the accounts it restores only after its window
    // opened, and counts itself busy until then: look once it is idle.
    if settle::until_idle(root, Duration::from_millis(100), timeout)?.is_none() {
        return Err(Failure::new(
            1,
            "Timeout",
            "the app did not settle in time; see the status line",
        ));
    }
    let snapshot = view::fetch_snapshot(root, false)?;
    // The account a login of this user made in this root before, if the app
    // lists it: the core's CT-13, asked once, of this settled snapshot.
    let logins = read_logins(root);
    let recorded = logins.get(&user.localpart).and_then(Value::as_str);
    let known =
        kyubi_core::ctl::login_known(&login_seen(&snapshot.accounts), recorded.map(str::as_bytes))
            .and_then(|at| snapshot.accounts.get(at))
            .map(|a| a.reference.clone());
    if let Some(reference) = known {
        return wait_syncing(root, &reference, role, timeout);
    }
    let before = snapshot.accounts.len();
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
            panel: None,
        },
    )?)?;
    let started = Instant::now();
    let synced = loop {
        // The account the request added, once it syncs: the core's CT-14,
        // asked of every snapshot read after the request, with the number
        // of accounts the snapshot `login_known` was asked of listed.
        if let Response::Snapshot(snapshot) = call(root, &Request::Snapshot { unredacted: false })?
            && let Some(account) =
                kyubi_core::ctl::login_made(&login_seen(&snapshot.accounts), before)
                    .and_then(|at| snapshot.accounts.get(at))
        {
            record_login(root, &user.localpart, &account.id)?;
            break json!({
                "account": account.reference,
                "role": role,
                "state": account.state,
                "rooms": account.rooms,
            });
        }
        if started.elapsed() > timeout {
            return Err(Failure::new(
                1,
                "Timeout",
                "the account did not reach syncing in time; see the status line",
            ));
        }
        pause(250);
    };
    let Some(key) = &user.recovery_key else {
        return Ok(synced);
    };
    dispatched(call(
        root,
        &Request::Do {
            action: "account_manager::Recover".to_owned(),
            args: json!({ "account": before + 1, "key": key }),
            panel: None,
        },
    )?)?;
    loop {
        let recovery = match call(root, &Request::Snapshot { unredacted: false })? {
            Response::Snapshot(snapshot) => snapshot
                .accounts
                .get(before)
                .and_then(|a| a.recovery.clone()),
            other => return Err(unexpected(&other)),
        };
        match recovery.as_deref() {
            Some("recovered") => {
                let mut done = synced;
                done["recovery"] = json!("recovered");
                return Ok(done);
            }
            Some("failed") => {
                return Err(Failure::new(
                    1,
                    "Failed",
                    "the account's device did not recover with the seeded key; see the status line",
                ));
            }
            _ => {}
        }
        if started.elapsed() > timeout {
            return Err(Failure::new(
                1,
                "Timeout",
                "the account's device did not recover in time; see the status line",
            ));
        }
        pause(250);
    }
}
