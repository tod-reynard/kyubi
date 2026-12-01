// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kyubi, a keyboard-driven Matrix client: startup, wiring, the tokio runtime
//! and the window ([crate map](../../docs/architecture.md#crate-map)).
//!
//! Startup converts its inputs and asks the core: which directories to use
//! (`kyubi_core::dirs::choose_root`, DR-1 to DR-4) and, in a development
//! build started with `--automation`, whether the automation endpoint may
//! start (`automation_may_start`, AG-1 to AG-4); which store keeps the
//! secrets (`kyubi_core::storage::choose_secret_store`, ST-1 to ST-3), which
//! also says whether the harness allowlist is in force (D26). It installs
//! kyubi's logging layer, which redacts every value before the ring buffer
//! stores it (D22, D33), and hands the UI the account manager.

#![warn(dead_code_pub_in_binary)]

mod logs;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::str::FromStr as _;
use std::sync::Arc;

use kyubi_core::dirs::{BuildKind, RootChoice, RootSource};
use kyubi_core::network::UrlParts;
use kyubi_matrix::account::manager::Manager;
use kyubi_matrix::storage::{AccountBook, SecretStore};
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;

// Linked for the parts startup wires in later milestones.
use kyubi_feature_api as _;
use kyubi_media as _;
use kyubi_settings as _;
use miette as _;
use tracing as _;

/// The command line.
struct Args {
    data_root: Option<PathBuf>,
    automation: bool,
    /// `--log-filter <directives>`, which overrides `log.filter` for this run
    /// (D34).
    log_filter: Option<String>,
    /// `--window shown|background|minimized`, accepted only with `--automation`.
    window: Option<kyubi_ui::WindowPresence>,
}

/// What `kyubi` was asked to do.
enum Run {
    /// Start the app.
    App(Args),
    /// `kyubi logs <file> [--show FIELD]...`: print a log file's outline.
    Logs { file: PathBuf, show: Vec<String> },
}

/// Parses the command line: `logs <file> [--show FIELD]...`, or the app's
/// `--data-root <dir>`, `--automation` and `--log-filter <directives>`.
fn parse_args() -> Result<Run, String> {
    let mut it = std::env::args_os().skip(1).peekable();
    if it.peek().and_then(|a| a.to_str()) == Some("logs") {
        it.next();
        let file = it.next().ok_or("logs needs a log file")?;
        let mut show = Vec::new();
        while let Some(arg) = it.next() {
            match arg.to_str() {
                Some("--show") => {
                    let field = it.next().ok_or("--show needs a field name")?;
                    show.push(field.to_string_lossy().into_owned());
                }
                _ => return Err("logs takes <file> and --show FIELD".to_owned()),
            }
        }
        return Ok(Run::Logs {
            file: PathBuf::from(file),
            show,
        });
    }
    let mut args = Args {
        data_root: None,
        automation: false,
        log_filter: None,
        window: None,
    };
    while let Some(arg) = it.next() {
        match arg.to_str() {
            Some("--automation") => args.automation = true,
            Some("--data-root") => {
                let dir = it.next().ok_or("--data-root needs a directory")?;
                args.data_root = Some(PathBuf::from(dir));
            }
            Some("--log-filter") => {
                let filter = it.next().ok_or("--log-filter needs directives")?;
                args.log_filter = Some(filter.to_string_lossy().into_owned());
            }
            Some("--window") => {
                let presence = it
                    .next()
                    .ok_or("--window needs shown, background or minimized")?;
                args.window = Some(match presence.to_str() {
                    Some("shown") => kyubi_ui::WindowPresence::Shown,
                    Some("background") => kyubi_ui::WindowPresence::Background,
                    Some("minimized") => kyubi_ui::WindowPresence::Minimized,
                    _ => return Err("--window takes shown, background or minimized".to_owned()),
                });
            }
            _ => {
                return Err(
                    "unknown argument; kyubi takes --data-root <dir>, --automation, \
                     --log-filter <directives>, --window <presence>, or logs <file>"
                        .to_owned(),
                );
            }
        }
    }
    Ok(Run::App(args))
}

/// The three directories kyubi uses, from the core's choice.
struct Dirs {
    /// The override root, when there is one.
    root: Option<PathBuf>,
    _config: PathBuf,
    data: PathBuf,
    cache: PathBuf,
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
            data: root.join(kyubi_core::dirs::DATA_DIR),
            cache: root.join(kyubi_core::dirs::CACHE_DIR),
            root: Some(root),
        });
    }
    let project = directories::ProjectDirs::from("", "", "kyubi")
        .ok_or("no platform directories for this user")?;
    Ok(Dirs {
        root: None,
        _config: project.config_dir().to_path_buf(),
        data: project.data_dir().to_path_buf(),
        cache: project.cache_dir().to_path_buf(),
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

/// The harness file's homeserver allowlist, when the root holds one.
fn read_harness(root: &Path) -> Option<Vec<String>> {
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
}

/// The accounts' state at rest: the secret store the core chose (ST-1 to
/// ST-3), the harness allowlist, in force exactly when that store is the
/// fixture store, whose conditions are D26's, and the account book: the
/// state key and the sealed registry, opened as the core's
/// `state_key_action` says (ST-8).
struct Accounts {
    store: Arc<dyn SecretStore>,
    allowlist: Vec<UrlParts>,
    book: Arc<AccountBook>,
}

fn open_accounts(build: BuildKind, source: RootSource, dirs: &Dirs) -> Result<Accounts, String> {
    let harness = dirs.root.as_deref().and_then(read_harness);
    let keyring = kyubi_matrix::storage::OsKeyring::open(kyubi_matrix::storage::KEYRING_SERVICE);
    let choice = kyubi_core::storage::choose_secret_store(
        build,
        source,
        harness.is_some(),
        kyubi_core::storage::KeyStorage::Keyring,
        keyring.is_ok(),
    );
    let (store, allowlist): (Arc<dyn SecretStore>, Vec<UrlParts>) = match choice.store {
        kyubi_core::storage::SecretStore::FixtureFile => fixture_store(dirs, harness)?,
        kyubi_core::storage::SecretStore::OsKeyring => (
            Arc::new(keyring.map_err(|e| format!("the keyring did not open: {e}"))?),
            Vec::new(),
        ),
        kyubi_core::storage::SecretStore::Passphrase => {
            return Err(
                "no keyring opened, and the passphrase fallback is not built yet (TODO.md)"
                    .to_owned(),
            );
        }
    };
    std::fs::create_dir_all(&dirs.data)
        .map_err(|e| format!("could not create the data directory: {e}"))?;
    let book = AccountBook::open(store.as_ref(), &dirs.data)
        .map_err(|e| format!("the account registry did not open: {e}"))?;
    if book.set_aside().is_some() {
        // The state key was lost, so the registry it sealed was moved aside
        // untouched and a fresh one started (ST-8). The user is told on
        // stderr until the account manager can show it.
        let _reported = refuse(
            "the account registry did not open under a missing state key; 
             it was kept beside a fresh one",
        );
    }
    Ok(Accounts {
        store,
        allowlist,
        book: Arc::new(book),
    })
}

/// The account manager over the opened accounts. The registry's
/// homeservers are known to the log redactor from the start (D33).
fn account_manager(
    accounts: Accounts,
    dirs: &Dirs,
    runtime: tokio::runtime::Handle,
    redactor: &logs::Redactor,
) -> Manager {
    if let Ok(registry) = accounts.book.registry() {
        for entry in &registry.accounts {
            if let Ok(parts) = kyubi_matrix::account::url_parts(&entry.homeserver, "homeserver") {
                redactor.know(&parts.host);
            }
        }
    }
    let known = redactor.clone();
    Manager::new(
        runtime,
        accounts.store,
        dirs.data.clone(),
        dirs.cache.clone(),
        accounts.allowlist,
        kyubi_net::detect_environment(),
        accounts.book,
    )
    .with_known_servers(Arc::new(move |name: &str| known.know(name)))
}

/// The fixture credential store in the harness root, and the harness list
/// as URL parts. Only development builds have the store; the core never
/// chooses it in a release build (ST-3).
#[cfg(debug_assertions)]
fn fixture_store(
    dirs: &Dirs,
    harness: Option<Vec<String>>,
) -> Result<(Arc<dyn SecretStore>, Vec<UrlParts>), String> {
    let store = kyubi_matrix::storage::FileStore::new(&dirs.data.join("fixture-secrets"))
        .map_err(|e| format!("the fixture credential store did not open: {e}"))?;
    let list = harness
        .unwrap_or_default()
        .iter()
        .map(|url| kyubi_matrix::account::url_parts(url, "harness"))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("the harness file names a bad URL: {e}"))?;
    Ok((Arc::new(store), list))
}

#[cfg(not(debug_assertions))]
fn fixture_store(
    _dirs: &Dirs,
    _harness: Option<Vec<String>>,
) -> Result<(Arc<dyn SecretStore>, Vec<UrlParts>), String> {
    Err("a release build has no fixture credential store".to_owned())
}

/// `kyubi logs`: one outline object per line on stdout.
fn print_outline(file: &Path, show: &[String]) -> ExitCode {
    match logs::outline_file(file, show) {
        Ok(lines) => {
            #[expect(
                clippy::print_stdout,
                reason = "`kyubi logs` prints its outline on stdout, as D22 designs it"
            )]
            for line in lines {
                println!("{line}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => refuse(&format!("could not read the log file: {e}")),
    }
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(Run::App(args)) => args,
        Ok(Run::Logs { file, show }) => return print_outline(&file, &show),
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

    let accounts = match open_accounts(build, source, &dirs) {
        Ok(accounts) => accounts,
        Err(reason) => return refuse(&reason),
    };
    // The homeservers of the accounts stored in the root, for the gate
    // (AG-1: no stored account outside the harness allowlist).
    let stored: Vec<String> = match accounts.book.registry() {
        Ok(registry) => registry
            .accounts
            .into_iter()
            .map(|e| e.homeserver)
            .collect(),
        Err(e) => return refuse(&e.to_string()),
    };
    let automation = match start_gate(build, args.automation, source, dirs.root.as_ref(), &stored) {
        Ok(automation) => automation,
        Err(reason) => return refuse(&reason),
    };
    // A window that is minimized or never focused is for automation sessions,
    // whose endpoint still draws, screenshots and drives it. A person starting
    // kyubi always gets the window shown and focused.
    if args.window.is_some() && !args.automation {
        return refuse("--window is only for automation sessions; add --automation");
    }
    let presence = args.window.unwrap_or(kyubi_ui::WindowPresence::Shown);

    // The logging layer, before anything logs: every value redacted, then
    // stored in the ring. The core chooses where the filter comes from
    // (D34, LF-1 to LF-4): the flag, else `RUST_LOG` in a development build,
    // else `log.filter`, which is its default until settings exist (M3).
    // No source can turn the redactor off: it runs before the filter keeps a
    // record.
    let rust_log = if cfg!(debug_assertions) {
        std::env::var("RUST_LOG").ok()
    } else {
        None
    };
    let directives =
        match kyubi_core::logs::choose_filter(build, args.log_filter.is_some(), rust_log.is_some())
        {
            kyubi_core::logs::FilterSource::Flag => args.log_filter.clone().unwrap_or_default(),
            kyubi_core::logs::FilterSource::Environment => rust_log.unwrap_or_default(),
            kyubi_core::logs::FilterSource::Setting => logs::DEFAULT_FILTER.to_owned(),
        };
    let redactor = match logs::Redactor::new() {
        Ok(redactor) => redactor,
        Err(e) => return refuse(&e.to_string()),
    };
    let ring = kyubi_ui::logs::LogRing::default();
    let filter = match tracing_subscriber::filter::Targets::from_str(&directives) {
        Ok(filter) => filter,
        Err(e) => return refuse(&format!("the log filter does not parse: {e}")),
    };
    let layer = tracing_subscriber::Layer::with_filter(
        logs::RingLayer::new(redactor.clone(), ring.clone()),
        filter,
    );
    if tracing_subscriber::registry()
        .with(layer)
        .try_init()
        .is_err()
    {
        return refuse("a logging subscriber was already installed");
    }

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => return refuse(&format!("could not start the async runtime: {e}")),
    };
    let handle = runtime.handle().clone();
    let manager = Arc::new(account_manager(accounts, &dirs, handle.clone(), &redactor));
    let failed = std::rc::Rc::new(std::cell::Cell::new(false));
    let failed_in_app = std::rc::Rc::clone(&failed);
    gpui_platform::application().run(move |cx: &mut gpui::App| {
        kyubi_ui::init(cx);
        gpui_tokio::init_from_handle(cx, handle.clone());
        cx.set_global(kyubi_ui::accounts::AccountsGlobal(Arc::clone(&manager)));
        cx.set_global(kyubi_ui::logs::LogRingGlobal(ring.clone()));
        match kyubi_ui::open_main_window(cx, presence) {
            Ok((window, workspace)) => {
                if let Some(start) = automation
                    && let Err(e) = start(window.into(), workspace, &handle, cx)
                {
                    let _reported = refuse(&format!("the automation endpoint did not start: {e}"));
                    failed_in_app.set(true);
                    cx.quit();
                }
                if presence == kyubi_ui::WindowPresence::Shown {
                    cx.activate(true);
                }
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
    stored: &[String],
) -> Result<Option<StartEndpoint>, String> {
    if !flag {
        return Ok(None);
    }
    let harness: Option<Vec<String>> = root.and_then(|root| read_harness(root));
    let permit =
        kyubi_core::dirs::automation_may_start(build, flag, source, harness.as_deref(), stored)
            .map_err(|refusal| format!("the automation endpoint may not start: {refusal:?}"))?;
    let root = root
        .cloned()
        .ok_or("the automation endpoint needs a data-root override")?;
    let reveal = kyubi_automation::RevealInputs {
        root: source,
        harness: harness.unwrap_or_default(),
    };
    Ok(Some(Box::new(move |window, workspace, handle, cx| {
        kyubi_automation::start(permit, &root, handle, window, workspace, reveal, cx)
    })))
}

#[cfg(not(feature = "automation"))]
fn start_gate(
    _build: BuildKind,
    flag: bool,
    _source: RootSource,
    _root: Option<&PathBuf>,
    _stored: &[String],
) -> Result<Option<StartEndpoint>, String> {
    if flag {
        return Err(
            "this build has no automation endpoint; build with `just automation-build`".to_owned(),
        );
    }
    Ok(None)
}
