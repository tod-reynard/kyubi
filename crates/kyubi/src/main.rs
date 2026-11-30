// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kyubi, a keyboard-driven Matrix client: startup, wiring, the tokio runtime
//! and the window ([crate map](../../docs/architecture.md#crate-map)).
//!
//! Startup converts its inputs and asks the core: which directories to use
//! (`kyubi_core::dirs::choose_root`, DR-1 to DR-4) and, in a development
//! build started with `--automation`, whether the automation endpoint may
//! start (`automation_may_start`, AG-1 to AG-4). Accounts come in M2.

#![warn(dead_code_pub_in_binary)]

use std::path::PathBuf;
use std::process::ExitCode;

use kyubi_core::dirs::{BuildKind, RootChoice, RootSource};

// Linked for the parts startup wires in later milestones.
use kyubi_feature_api as _;
use kyubi_matrix as _;
use kyubi_media as _;
use kyubi_net as _;
use kyubi_settings as _;
use miette as _;
use serde_json as _;
use tracing as _;
use tracing_subscriber as _;

/// The command line M1 understands.
struct Args {
    data_root: Option<PathBuf>,
    automation: bool,
}

/// Parses `--data-root <dir>` and `--automation`; anything else is an error.
fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        data_root: None,
        automation: false,
    };
    let mut it = std::env::args_os().skip(1);
    while let Some(arg) = it.next() {
        match arg.to_str() {
            Some("--automation") => args.automation = true,
            Some("--data-root") => {
                let dir = it.next().ok_or("--data-root needs a directory")?;
                args.data_root = Some(PathBuf::from(dir));
            }
            _ => {
                return Err(
                    "unknown argument; kyubi takes --data-root <dir> and --automation".to_owned(),
                );
            }
        }
    }
    Ok(args)
}

/// The three directories kyubi uses, from the core's choice.
struct Dirs {
    /// The override root, when there is one.
    root: Option<PathBuf>,
    _config: PathBuf,
    _data: PathBuf,
    _cache: PathBuf,
}

fn directories(
    choice: RootChoice,
    flag: Option<PathBuf>,
    env: Option<PathBuf>,
) -> Result<Dirs, String> {
    let root = match choice.source {
        RootSource::Flag => flag,
        RootSource::Environment => env,
        RootSource::PlatformDefaults => None,
    };
    if let Some(root) = root {
        return Ok(Dirs {
            _config: root.join(kyubi_core::dirs::CONFIG_DIR),
            _data: root.join(kyubi_core::dirs::DATA_DIR),
            _cache: root.join(kyubi_core::dirs::CACHE_DIR),
            root: Some(root),
        });
    }
    let project = directories::ProjectDirs::from("", "", "kyubi")
        .ok_or("no platform directories for this user")?;
    Ok(Dirs {
        root: None,
        _config: project.config_dir().to_path_buf(),
        _data: project.data_dir().to_path_buf(),
        _cache: project.cache_dir().to_path_buf(),
    })
}

/// Reports a startup refusal on stderr, which `kyubi-ctl launch` reads, and
/// exits with failure.
fn refuse(reason: &str) -> ExitCode {
    #[expect(
        clippy::print_stderr,
        reason = "startup refusals go to stderr before any logging exists; kyubi-ctl launch reports them"
    )]
    {
        eprintln!("kyubi: {reason}");
    }
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(reason) => return refuse(&reason),
    };
    let build = if cfg!(debug_assertions) {
        BuildKind::Development
    } else {
        BuildKind::Release
    };
    // KYUBI_DATA_ROOT is read only in development builds (D26); the core
    // proves a release build ignores it anyway (DR-2).
    let env = if cfg!(debug_assertions) {
        std::env::var_os("KYUBI_DATA_ROOT").map(PathBuf::from)
    } else {
        None
    };
    let choice = kyubi_core::dirs::choose_root(build, args.data_root.is_some(), env.is_some());
    let source = choice.source;
    let dirs = match directories(choice, args.data_root, env) {
        Ok(dirs) => dirs,
        Err(reason) => return refuse(&reason),
    };

    let automation = match start_gate(build, args.automation, source, dirs.root.as_ref()) {
        Ok(automation) => automation,
        Err(reason) => return refuse(&reason),
    };

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => return refuse(&format!("could not start the async runtime: {e}")),
    };
    let handle = runtime.handle().clone();
    let failed = std::rc::Rc::new(std::cell::Cell::new(false));
    let failed_in_app = std::rc::Rc::clone(&failed);
    gpui_platform::application().run(move |cx: &mut gpui::App| {
        kyubi_ui::init(cx);
        gpui_tokio::init_from_handle(cx, handle.clone());
        match kyubi_ui::open_main_window(cx) {
            Ok((window, workspace)) => {
                if let Some(start) = automation
                    && let Err(e) = start(window.into(), workspace, &handle, cx)
                {
                    let _reported = refuse(&format!("the automation endpoint did not start: {e}"));
                    failed_in_app.set(true);
                    cx.quit();
                }
                cx.activate(true);
            }
            Err(e) => {
                let _reported = refuse(&format!("could not open the window: {e}"));
                failed_in_app.set(true);
                cx.quit();
            }
        }
    });
    drop(runtime);
    if failed.get() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// What starts the endpoint once the window exists.
type StartEndpoint = Box<
    dyn FnOnce(
        gpui::AnyWindowHandle,
        gpui::Entity<kyubi_ui::Workspace>,
        &tokio::runtime::Handle,
        &mut gpui::App,
    ) -> anyhow::Result<()>,
>;

/// Converts the gate's inputs and asks the core (AG-1 to AG-4). Without
/// `--automation` there is nothing to start.
#[cfg(feature = "automation")]
fn start_gate(
    build: BuildKind,
    flag: bool,
    source: RootSource,
    root: Option<&PathBuf>,
) -> Result<Option<StartEndpoint>, String> {
    if !flag {
        return Ok(None);
    }
    // The harness file's homeserver allowlist, when the root holds one.
    let harness: Option<Vec<String>> = root.and_then(|root| {
        let text = std::fs::read_to_string(root.join("harness.json")).ok()?;
        let value: serde_json::Value = serde_json::from_str(&text).ok()?;
        Some(
            value
                .get("homeservers")?
                .as_array()?
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect(),
        )
    });
    // No account registry exists before M2, so no account is stored.
    let stored: Vec<String> = Vec::new();
    let permit =
        kyubi_core::dirs::automation_may_start(build, flag, source, harness.as_deref(), &stored)
            .map_err(|refusal| format!("the automation endpoint may not start: {refusal:?}"))?;
    let root = root
        .cloned()
        .ok_or("the automation endpoint needs a data-root override")?;
    Ok(Some(Box::new(move |window, workspace, handle, cx| {
        kyubi_automation::start(permit, &root, handle, window, workspace, cx)
    })))
}

#[cfg(not(feature = "automation"))]
fn start_gate(
    _build: BuildKind,
    flag: bool,
    _source: RootSource,
    _root: Option<&PathBuf>,
) -> Result<Option<StartEndpoint>, String> {
    if flag {
        return Err(
            "this build has no automation endpoint; build with `just automation-build`".to_owned(),
        );
    }
    Ok(None)
}
