// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kyubi, a Matrix client for mouse and keyboard alike: startup, wiring, the
//! tokio runtime and the window
//! ([crate map](../../docs/architecture.md#crate-map)).
//!
//! Startup converts its inputs and asks the core: which directories to use
//! (`kyubi_core::dirs::choose_root`, DR-1 to DR-4) and, in a development
//! build started with `--automation`, whether the automation endpoint may
//! start (`automation_may_start`, AG-1 to AG-4); which store keeps the
//! secrets (`kyubi_core::storage::choose_secret_store`, ST-3 to ST-5), which
//! also says whether the harness allowlist is in force (D26). It loads the
//! settings store with the command line's `--set` values (D34, SR-22),
//! installs kyubi's logging layer, which redacts every value before the
//! ring buffer stores it (D22, D33), and hands the UI the account manager
//! and the settings store.
//!
//! `kyubi config ...` reads the settings files without the GUI, accounts or
//! network ([`config`]).

#![warn(dead_code_pub_in_binary)]
// A release build is a windowed program: started from the Start menu it opens
// no console. Development builds stay console programs, whose output
// `kyubi-ctl` and a terminal read (docs/implementation/rust.md, Windows).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod authenticate;
#[cfg(target_os = "linux")]
mod bus_caller;
mod config;
mod contrast;
#[cfg(test)]
mod core_rules_tests;
#[cfg(any(windows, test))]
mod data_move;
mod edit_text;
mod features;
mod folders;
mod icon_menu;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod launcher;
mod links;
mod locking;
mod log_files;
mod logs;
mod reports;
mod room_settings;
mod start_again;
#[cfg(all(test, feature = "automation"))]
mod start_rules_tests;
mod stop;
mod vault;
mod wakes;
mod window_looks;

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::str::FromStr as _;
use std::sync::Arc;
use std::time::Duration;

use kyubi_core::choose_profile::Brought;
use kyubi_core::dirs::{BuildKind, RootChoice, RootSource};
use kyubi_core::network::UrlParts;
use kyubi_core::outside_link::takes_part;
use kyubi_core::storage::{KeyStorage, OldFileStep, PassphraseStart};
use kyubi_decoder::{Decoder, Program};
use kyubi_matrix::account::manager::{ClientSettings, Manager, RestoreInputs};
use kyubi_matrix::account::own_users::OwnUsers;
use kyubi_matrix::account::tor_service::{TorService, TorSetup};
use kyubi_matrix::account::{BackupDownload, KeyExchange, ReceiveFrom, SendTo, Threading};
use kyubi_matrix::log_events;
use kyubi_matrix::storage::{
    AccountBook, OsKeyring, PassphraseStore, Registry, SecretStore, StateKey, StoreError, key_move,
};
use kyubi_net::tor::{HelperCommand, TorConfig, TorDirs};
use kyubi_platform::{InstanceError, SoleInstance, hold_instance};
use kyubi_settings::store::{AccountInfo, Context, Place, Settings};
use kyubi_ui::at_rest::{Again, KeysGlobal};
use kyubi_ui::stage::{ProfileSettings, ProfileSettingsGlobal};
use kyubi_ui::unlock::{Ask, Opened as Unlocked};
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;

// Linked for the parts startup wires in later milestones.
use kyubi_media as _;
use miette as _;
use tracing as _;

/// How long a start waits for a kyubi that is quitting, whose accounts may
/// take five seconds to end.
const QUITTING: Duration = Duration::from_secs(8);

/// The setting `--log-filter` is the shorthand for (D34).
const LOG_FILTER: &str = "advanced.logs.filter";

/// What an automation session logs where `RUST_LOG` is not set, as if it
/// were (D770): kyubi's own `debug` events too, which say what a test or an
/// agent waits for.
const AUTOMATION_LOG: &str = "warn,kyubi=debug";

/// The D43 setting the account manager passes to the egress decision.
const IPV4_ONLY: &str = "network.connections.ipv4_only";

/// The D720 setting each account's TLS connections are made with.
const KEY_EXCHANGE: &str = "network.connections.key_exchange";

/// The NP-4 setting the account manager passes to the core's account policy.
const REQUIRE_TOR: &str = "network.tor.required";

/// The NP-9 setting the account manager passes to the core's account policy.
const DETECT_ENVIRONMENT: &str = "network.tor.detect_environment";

/// The setting the account manager builds each new account's client with.
const BACKUP_DOWNLOAD: &str = "security.encryption.backup_download";

/// The trust a client requires of a sender's device (MSC4153), fixed when
/// the client is built and kept by the key pool for the account's actor.
const RECEIVE_FROM: &str = "security.encryption.receive_from";
const SEND_TO: &str = "security.encryption.send_to";

/// The threads module's subscriptions setting, which fixes each new
/// account's client's threading support (features-and-mscs.md, Threads).
const THREADS_SUBSCRIPTIONS: &str = "messages.threads.subscriptions";

/// The longest start delay of an account (D11).
const STARTUP_DELAY_MAX: &str = "privacy.timing.startup_delay_max_secs";

/// The setting that makes an account wait before it starts and stops with
/// its profile (D134).
const WITHIN_PROFILE: &str = "privacy.timing.within_profile";

/// The command line.
#[derive(Debug, Default)]
struct Args {
    data_root: Option<PathBuf>,
    automation: bool,
    /// `--set <key>=<value>`, and `--log-filter <directives>` as
    /// `--set advanced.logs.filter=<directives>` (D34), in command-line order: a later
    /// value for a key replaces an earlier one. They are never written to a
    /// file (SR-22).
    sets: Vec<(String, String)>,
    /// `--profile <name>`: the profile to show instead of the one
    /// `general.start.profile` names (D134).
    profile: Option<String>,
    /// `--choose-profile`: show the list of profiles and connect none (D1340).
    choose: bool,
    /// `--window shown|background|minimized`, accepted only with `--automation`.
    window: Option<kyubi_ui::WindowPresence>,
    /// `--start-again <why>`, which only a kyubi that starts the next one
    /// gives ([`start_again`]).
    again: Option<Again>,
}

/// What `kyubi` was asked to do.
#[derive(Debug)]
enum Run {
    /// Start the app.
    App(Args),
    /// `kyubi logs [<file>] [--show FIELD]...`: list the log files, or print
    /// one's outline.
    Logs(log_files::Command),
    /// `kyubi reports [<file>]`: list the reports of freezes and panics, or
    /// print one.
    Reports(reports::command::Command),
    /// `kyubi [--data-root <dir>] config <subcommand>`.
    Config {
        /// `--data-root`, before or after the subcommand.
        data_root: Option<PathBuf>,
        /// What to do.
        command: config::Command,
    },
}

const USAGE: &str = "kyubi takes --data-root <dir>, --profile <name> or --choose-profile, --automation, \
     --set <key>=<value>, --log-filter <directives>, --window <presence>; or --open-link <link>; or \
     logs [<file>]; or reports [<file>]; or config check|path|defaults|schema|get|edit";

/// Parses the command line: `logs [<file>] [--show FIELD]...`, `reports
/// [<file>]`, `config ...`, or the app's `--data-root <dir>`, `--profile
/// <name>` or `--choose-profile`, `--automation`, `--set <key>=<value>`,
/// `--log-filter <directives>` and
/// `--window <presence>`.
fn parse_args(argv: impl IntoIterator<Item = OsString>) -> Result<Run, String> {
    let mut it = argv.into_iter().peekable();
    if it.peek().and_then(|a| a.to_str()) == Some("logs") {
        it.next();
        return log_files::parse(&mut it).map(Run::Logs);
    }
    if it.peek().and_then(|a| a.to_str()) == Some("reports") {
        it.next();
        return reports::command::parse(&mut it).map(Run::Reports);
    }
    let mut args = Args::default();
    while let Some(arg) = it.next() {
        match arg.to_str() {
            Some("--automation") => args.automation = true,
            Some("--data-root") => {
                let dir = it.next().ok_or("--data-root needs a directory")?;
                args.data_root = Some(PathBuf::from(dir));
            }
            Some(start_again::PROFILE) => {
                let name = it.next().ok_or("--profile needs a profile's name")?;
                let name = name.to_str().ok_or("--profile takes UTF-8 text")?;
                args.profile = Some(name.to_owned());
            }
            Some(start_again::CHOOSE_PROFILE) => args.choose = true,
            Some("--set") => {
                let pair = it.next().ok_or("--set needs <key>=<value>")?;
                let pair = pair.to_str().ok_or("--set takes UTF-8 text")?;
                let (key, value) = pair
                    .split_once('=')
                    .filter(|(key, _)| !key.is_empty())
                    .ok_or("--set takes <key>=<value>")?;
                args.sets.push((key.to_owned(), value.to_owned()));
            }
            Some("--log-filter") => {
                let filter = it.next().ok_or("--log-filter needs directives")?;
                let filter = filter.to_str().ok_or("--log-filter takes UTF-8 text")?;
                args.sets.push((LOG_FILTER.to_owned(), filter.to_owned()));
            }
            Some(start_again::FLAG) => {
                let why = it.next().as_deref().and_then(start_again::reason);
                args.again = Some(why.ok_or("--start-again is Kyubi's own option")?);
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
            // `config` comes first, after `--data-root` at most.
            Some("config")
                if !args.automation
                    && args.sets.is_empty()
                    && args.window.is_none()
                    && args.profile.is_none()
                    && !args.choose =>
            {
                let (data_root, command) = config::parse(&mut it, args.data_root)?;
                return Ok(Run::Config { data_root, command });
            }
            _ => return Err(format!("unknown argument; {USAGE}")),
        }
    }
    if args.choose && args.profile.is_some() {
        return Err("--choose-profile and --profile contradict each other".to_owned());
    }
    Ok(Run::App(args))
}

/// The three directories kyubi uses, from the core's choice.
#[derive(Clone)]
struct Dirs {
    /// The override root, when there is one.
    root: Option<PathBuf>,
    config: PathBuf,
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
            config: root.join(kyubi_core::dirs::CONFIG_DIR),
            data: root.join(kyubi_core::dirs::DATA_DIR),
            cache: root.join(kyubi_core::dirs::CACHE_DIR),
            root: Some(root),
        });
    }
    let project = platform_directories()?;
    Ok(Dirs {
        root: None,
        config: project.config_dir().to_path_buf(),
        // Not `data_dir`, which on Windows is copied to a server where
        // profiles roam (B621). Elsewhere the two are one.
        data: project.data_local_dir().to_path_buf(),
        cache: project.cache_dir().to_path_buf(),
    })
}

/// The directories the platform gives kyubi.
fn platform_directories() -> Result<directories::ProjectDirs, String> {
    directories::ProjectDirs::from("", "", "kyubi")
        .ok_or_else(|| "no platform directories for this user".to_owned())
}

/// This build's kind.
fn build_kind() -> BuildKind {
    if cfg!(debug_assertions) {
        BuildKind::Development
    } else {
        BuildKind::Release
    }
}

/// The directories the core chooses from `--data-root` and, in a
/// development build only, `KYUBI_DATA_ROOT` (D26; DR-2 proves a release
/// build ignores it anyway).
fn choose_dirs(build: BuildKind, flag: Option<PathBuf>) -> Result<(RootSource, Dirs), String> {
    let env = if cfg!(debug_assertions) {
        std::env::var_os("KYUBI_DATA_ROOT").map(PathBuf::from)
    } else {
        None
    };
    let choice = kyubi_core::dirs::choose_root(build, flag.is_some(), env.is_some());
    let source = choice.source;
    Ok((source, directories(choice, flag, env)?))
}

/// The settings store over `<config>`. The machine policy directory's
/// locations are only proposed, so none is read yet (TODO.md).
fn load_settings(config: &Path) -> Result<Settings, String> {
    Settings::load(kyubi_settings::store::Options {
        config: config.to_path_buf(),
        machine_policy: None,
        env: kyubi_net::environment_findings(),
        new_file_format: kyubi_settings::schema::FileFormat::Toml,
    })
    .map_err(|e| format!("the settings did not load: {e}"))
}

/// Puts each `--set` value into the store's command-line layer (SR-22).
/// Errors name the key, never the value.
fn apply_sets(settings: &mut Settings, sets: &[(String, String)]) -> Result<(), String> {
    for (key, text) in sets {
        let meta = settings
            .registry()
            .get(key)
            .ok_or_else(|| format!("--set names no setting: `{key}`"))?;
        let value = meta.value_from_text(text).map_err(|_quoting_the_value| {
            format!("--set {key}: the value does not fit the setting")
        })?;
        settings
            .set_command_line(key, value)
            .map_err(|e| format!("--set {key}: {e}"))?;
    }
    Ok(())
}

/// `advanced.logs.filter` as the store resolves it, the command line's value
/// included.
fn resolved_log_filter(settings: &Settings) -> Result<String, String> {
    let resolved = settings
        .stack(&Context::Window {
            profile: kyubi_core::settings::DEFAULT_PROFILE,
        })
        .and_then(|stack| stack.get(LOG_FILTER))
        .map_err(|e| format!("advanced.logs.filter did not resolve: {e}"))?;
    resolved
        .value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "advanced.logs.filter is not text".to_owned())
}

/// `network.connections.ipv4_only` as the store resolves it in `context` (D43),
/// which an account may set for itself (D145). A value that does not
/// resolve stops the start: the setting decides whether a direct account
/// may leave over IPv6, so it is never guessed.
fn resolved_ipv4_only(settings: &Settings, context: &Context<'_>) -> Result<bool, String> {
    let resolved = settings
        .stack(context)
        .and_then(|stack| stack.get(IPV4_ONLY))
        .map_err(|e| format!("network.connections.ipv4_only did not resolve: {e}"))?;
    resolved
        .value
        .as_bool()
        .ok_or_else(|| "network.connections.ipv4_only is not a boolean".to_owned())
}

/// `network.connections.key_exchange` as the store resolves it in `context`, converted
/// to the type `build_client` takes (D720). A value that does not resolve
/// stops the start, as for `network.connections.ipv4_only`.
fn resolved_key_exchange(
    settings: &Settings,
    context: &Context<'_>,
) -> Result<KeyExchange, String> {
    let resolved = settings
        .stack(context)
        .and_then(|stack| stack.get(KEY_EXCHANGE))
        .map_err(|e| format!("{KEY_EXCHANGE} did not resolve: {e}"))?;
    match resolved.value.as_str() {
        Some("post-quantum") => Ok(KeyExchange::PostQuantum),
        Some("classical") => Ok(KeyExchange::Classical),
        _ => Err(format!("{KEY_EXCHANGE} is not one of its values")),
    }
}

/// `network.tor.required` as the store resolves it in `context`, the derived
/// policy value of Tails and Whonix included. A profile may require Tor for
/// its own accounts (D145), so each account's own context is asked, never
/// one window's for all of them. A value that does not resolve stops the
/// start: it decides whether an account may connect without Tor, so it is
/// never guessed (NP-4).
fn resolved_require_tor(settings: &Settings, context: &Context<'_>) -> Result<bool, String> {
    let resolved = settings
        .stack(context)
        .and_then(|stack| stack.get(REQUIRE_TOR))
        .map_err(|e| format!("network.tor.required did not resolve: {e}"))?;
    resolved
        .value
        .as_bool()
        .ok_or_else(|| "network.tor.required is not a boolean".to_owned())
}

/// `network.tor.detect_environment` as the store resolves it. Its widest
/// scope is the application, so the window's stack gives the application's
/// value. A value that does not resolve stops the start, as for
/// `network.connections.ipv4_only`: it decides whether Tails or Whonix require
/// Tor (NP-9).
fn resolved_detect_environment(settings: &Settings) -> Result<bool, String> {
    let resolved = settings
        .stack(&Context::Window {
            profile: kyubi_core::settings::DEFAULT_PROFILE,
        })
        .and_then(|stack| stack.get(DETECT_ENVIRONMENT))
        .map_err(|e| format!("network.tor.detect_environment did not resolve: {e}"))?;
    resolved
        .value
        .as_bool()
        .ok_or_else(|| "network.tor.detect_environment is not a boolean".to_owned())
}

/// `privacy.timing.startup_delay_max_secs` as the store resolves it, an
/// application-scope setting. A value that does not resolve keeps the
/// profile from connecting, as for `network.connections.ipv4_only`: it bounds the
/// delays of the accounts that wait before they start (D134).
fn resolved_startup_delay(settings: &Settings) -> Result<u32, String> {
    let resolved = settings
        .stack(&Context::Window {
            profile: kyubi_core::settings::DEFAULT_PROFILE,
        })
        .and_then(|stack| stack.get(STARTUP_DELAY_MAX))
        .map_err(|e| format!("{STARTUP_DELAY_MAX} did not resolve: {e}"))?;
    resolved
        .value
        .as_u64()
        .and_then(|secs| u32::try_from(secs).ok())
        .ok_or_else(|| format!("{STARTUP_DELAY_MAX} is not a number of seconds"))
}

/// `network.tor.bridges` as the store resolves it: an application-scope
/// setting, read once at start. A value that does not resolve stops the
/// start: a user who needs bridges must not be connected without them.
fn resolved_bridges(settings: &Settings) -> Result<Vec<String>, String> {
    settings
        .stack(&Context::Window {
            profile: kyubi_core::settings::DEFAULT_PROFILE,
        })
        .and_then(|stack| stack.group::<kyubi_settings::groups::Tor>())
        .map(|tor| tor.bridges)
        .map_err(|e| format!("network.tor.bridges did not resolve: {e}"))
}

/// How long the Tor helper stays without an account (D1207), read once at
/// start. It decides nothing of a route, so its default stands in for a
/// value that does not resolve.
fn resolved_tor_linger(settings: &Settings) -> Duration {
    let tor = settings
        .stack(&Context::Window {
            profile: kyubi_core::settings::DEFAULT_PROFILE,
        })
        .and_then(|stack| stack.group::<kyubi_settings::groups::Tor>())
        .unwrap_or_default();
    Duration::from_secs(60) * tor.keep_running_minutes.get()
}

/// The one Tor helper of the application, `kyubi-tor` beside the running
/// executable, started once an account needs it (RS-9). Without the
/// executable's own path there is none, and a `tor` account waits.
fn tor_service(
    settings: &Settings,
    dirs: &Dirs,
    runtime: tokio::runtime::Handle,
) -> Result<Option<TorService>, String> {
    let config = TorConfig {
        bridges: resolved_bridges(settings)?,
        ..TorConfig::default()
    };
    let gate_delay_max_secs = resolved_startup_delay(settings)?;
    Ok(HelperCommand::beside_executable().ok().map(|command| {
        TorService::new(
            runtime,
            TorSetup {
                command,
                dirs: TorDirs {
                    state: dirs.data.join("tor").join("state"),
                    cache: dirs.cache.join("tor"),
                },
                config,
                gate_delay_max_secs,
                linger: resolved_tor_linger(settings),
            },
        )
    }))
}

/// What decodes received pictures: `kyubi-decoder` beside the running
/// executable (D850), and `kyubi-player` for HEIC and AVIF (D856). Without
/// the executable's own path no picture is shown.
fn picture_decoder() -> Decoder {
    let decoder =
        Program::beside_executable().map_or_else(|_unknown| Decoder::default(), Decoder::new);
    match kyubi_player::stills() {
        Ok(program) => decoder.with_stills(program),
        Err(_unknown) => decoder,
    }
}

/// What plays videos and sounds: `kyubi-player` beside the running executable
/// (D851), heard from the computer's speakers. Without the executable's own
/// path nothing plays.
fn plays_files() -> Option<kyubi_ui::workspace::Plays> {
    let players = kyubi_player::Players::beside_executable().ok()?;
    Some(kyubi_ui::workspace::Plays::new(
        move |file, fit, changed| {
            kyubi_player::Playback::start(
                players.clone(),
                Arc::new(file),
                fit,
                kyubi_sound::speakers(),
                changed,
            )
        },
    ))
}

/// Whether the account of `context` waits its own random time before it
/// starts and stops with its profile (`privacy.timing.within_profile`,
/// D134).
fn resolved_within_profile(settings: &Settings, context: &Context<'_>) -> Result<bool, String> {
    let resolved = settings
        .stack(context)
        .and_then(|stack| stack.get(WITHIN_PROFILE))
        .map_err(|e| format!("{WITHIN_PROFILE} did not resolve: {e}"))?;
    resolved
        .value
        .as_bool()
        .ok_or_else(|| format!("{WITHIN_PROFILE} is not a boolean"))
}

/// What connecting a profile is given for `accounts`, its own: the delays'
/// bound, which of them wait, when each connects, and each account's client settings resolved
/// in its own context, where its own layer counts (TODO.md, threads at
/// restore).
fn restore_inputs(settings: &Settings, accounts: &[String]) -> Result<RestoreInputs, String> {
    let mut inputs = RestoreInputs {
        max_secs: resolved_startup_delay(settings)?,
        ..RestoreInputs::default()
    };
    let mut modes = HashMap::with_capacity(accounts.len());
    for acct in accounts {
        let context = Context::Account {
            account: acct,
            place: Place::Account,
        };
        let id = kyubi_matrix::storage::AcctId::parse(acct)
            .map_err(|e| format!("the registry names a bad acct-id: {e}"))?;
        if resolved_within_profile(settings, &context)? {
            inputs.spread.insert(id);
        }
        modes.insert(id, kyubi_ui::start_mode(settings, acct));
        inputs
            .exits
            .insert(id, kyubi_ui::exit_settings(settings, acct));
        inputs
            .accounts
            .insert(id, client_settings(settings, &context)?);
    }
    inputs.modes = Some(modes);
    Ok(inputs)
}

/// What the window reads whenever it connects `profile` or adds an account
/// to it: the settings as they are at that moment, for a login into the
/// profile and for each of the profile's accounts.
fn settings_of_profile(settings: &Settings, profile: &str) -> Result<ProfileSettings, String> {
    let accounts: Vec<String> = settings
        .accounts()
        .filter(|(_, info)| info.profile == profile)
        .map(|(acct, _)| acct.to_owned())
        .collect();
    Ok(ProfileSettings {
        client: client_settings(settings, &Context::Window { profile })?,
        restore: restore_inputs(settings, &accounts)?,
    })
}

/// Every setting a client is built with, as the store resolves it in
/// `context`. One that does not resolve stops the start; threading alone
/// is off then.
fn client_settings(settings: &Settings, context: &Context<'_>) -> Result<ClientSettings, String> {
    Ok(ClientSettings {
        require_tor: resolved_require_tor(settings, context)?,
        ipv4_only: resolved_ipv4_only(settings, context)?,
        key_exchange: resolved_key_exchange(settings, context)?,
        backup_download: resolved_backup_download(settings, context)?,
        receive_from: resolved_receive_from(settings, context)?,
        send_to: resolved_send_to(settings, context)?,
        threading: resolved_threading(settings, context),
    })
}

/// The client settings of each profile there is, which a login into it
/// takes: the account manager adds accounts whose account scope is still
/// empty.
fn profile_settings(settings: &Settings) -> Result<BTreeMap<String, ClientSettings>, String> {
    settings
        .profiles()
        .into_iter()
        .map(|name| {
            let resolved = client_settings(settings, &Context::Window { profile: &name })?;
            Ok((name, resolved))
        })
        .collect()
}

/// `security.encryption.backup_download` as the store resolves it in `context`,
/// converted to the type `build_client` takes. A value that does not
/// resolve stops the start, as for `network.connections.ipv4_only`.
fn resolved_backup_download(
    settings: &Settings,
    context: &Context<'_>,
) -> Result<BackupDownload, String> {
    let resolved = settings
        .stack(context)
        .and_then(|stack| stack.get(BACKUP_DOWNLOAD))
        .map_err(|e| format!("security.encryption.backup_download did not resolve: {e}"))?;
    match resolved.value.as_str() {
        Some("once") => Ok(BackupDownload::Once),
        Some("once-and-per-message") => Ok(BackupDownload::OnceAndPerMessage),
        _ => Err("security.encryption.backup_download is not one of its values".to_owned()),
    }
}

/// `security.encryption.receive_from` as the store resolves it in `context`,
/// converted to the type `build_client` takes. A value that does not
/// resolve stops the start, as for `security.encryption.backup_download`.
fn resolved_receive_from(
    settings: &Settings,
    context: &Context<'_>,
) -> Result<ReceiveFrom, String> {
    let resolved = settings
        .stack(context)
        .and_then(|stack| stack.get(RECEIVE_FROM))
        .map_err(|e| format!("{RECEIVE_FROM} did not resolve: {e}"))?;
    match resolved.value.as_str() {
        Some("cross-signed") => Ok(ReceiveFrom::CrossSigned),
        Some("cross-signed-or-legacy") => Ok(ReceiveFrom::CrossSignedOrLegacy),
        Some("any-device") => Ok(ReceiveFrom::AnyDevice),
        _ => Err(format!("{RECEIVE_FROM} is not one of its values")),
    }
}

/// `security.encryption.send_to` as the store resolves it in `context`, converted
/// to the type `build_client` takes. A value that does not resolve stops
/// the start, as for `security.encryption.receive_from`.
fn resolved_send_to(settings: &Settings, context: &Context<'_>) -> Result<SendTo, String> {
    let resolved = settings
        .stack(context)
        .and_then(|stack| stack.get(SEND_TO))
        .map_err(|e| format!("{SEND_TO} did not resolve: {e}"))?;
    match resolved.value.as_str() {
        Some("verified-devices") => Ok(SendTo::VerifiedDevices),
        Some("cross-signed-devices") => Ok(SendTo::CrossSignedDevices),
        Some("all-devices") => Ok(SendTo::AllDevices),
        _ => Err(format!("{SEND_TO} is not one of its values")),
    }
}

/// The threading support a client is built with: on when the threads
/// module is linked, with subscriptions when `messages.threads.subscriptions`
/// resolves true in `context`. Without the module the key is not
/// registered, and threading is off.
fn resolved_threading(settings: &Settings, context: &Context<'_>) -> Threading {
    let Ok(stack) = settings.stack(context) else {
        return Threading::Off;
    };
    stack
        .get(THREADS_SUBSCRIPTIONS)
        .map_or(Threading::Off, |resolved| Threading::On {
            subscriptions: resolved.value.as_bool() == Some(true),
        })
}

/// Whether nobody can read stderr: a release build on Windows, a windowed
/// program, started from the Start menu and not from a terminal.
static UNSEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Connects a windowed release build to the terminal it was started from, so
/// that `kyubi logs`, `kyubi config` and a refusal print there.
/// Every other build has its console already.
fn connect_console() {
    if cfg!(all(windows, not(debug_assertions))) {
        let seen = kyubi_platform::attach_parent_console();
        UNSEEN.store(!seen, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Reports a startup refusal on stderr, which `kyubi-ctl launch` reads, or in
/// a dialog where nobody reads stderr, and exits with failure.
fn refuse(reason: &str) -> ExitCode {
    if UNSEEN.load(std::sync::atomic::Ordering::Relaxed) {
        kyubi_platform::error_dialog("Kyubi did not start", reason);
        return ExitCode::from(2);
    }
    #[expect(
        clippy::print_stderr,
        reason = "startup refusals go to stderr before any logging exists; kyubi-ctl launch reports them"
    )]
    {
        eprintln!("kyubi: {reason}");
    }
    ExitCode::from(2)
}

/// The harness file's homeserver allowlist; `None` when the root holds no
/// such file. One that is there and does not read as a harness file is an
/// error and never "none", which would open the root as one of the user's
/// own, with the OS keyring.
fn read_harness(root: &Path) -> Result<Option<Vec<String>>, String> {
    let text = match std::fs::read_to_string(root.join("harness.json")) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("the harness file could not be read: {e}")),
    };
    serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|value| {
            value
                .get("homeservers")?
                .as_array()?
                .iter()
                .map(|v| v.as_str().map(str::to_owned))
                .collect::<Option<Vec<String>>>()
        })
        .map(Some)
        .ok_or_else(|| "the harness file is damaged: it lists no homeservers".to_owned())
}

/// A group of application-scope settings as the store resolves it.
fn application_group<G: kyubi_settings::Setting>(settings: &Settings) -> Result<G, String> {
    settings
        .stack(&Context::Window {
            profile: kyubi_core::settings::DEFAULT_PROFILE,
        })
        .and_then(|stack| stack.group::<G>())
        .map_err(|e| format!("a setting did not resolve: {e}"))
}

/// `security.lock.key_storage`. A value that does not resolve stops the
/// start: it decides where a new installation's keys go.
fn key_storage(settings: &Settings) -> Result<KeyStorage, String> {
    use kyubi_settings::groups;
    let at_rest = application_group::<groups::AtRest>(settings)?;
    Ok(match at_rest.key_storage {
        groups::KeyStorage::Keyring => KeyStorage::Keyring,
        groups::KeyStorage::Passphrase => KeyStorage::Passphrase,
    })
}

/// The accounts' state at rest: the secret store the core chose (ST-3 to
/// ST-5), the harness allowlist, in force exactly when that store is the
/// fixture store, whose conditions are D26's, and the account book: the
/// state key and the sealed registry, opened as the core's
/// `state_key_action` says (ST-8, ST-18).
struct Accounts {
    store: Arc<dyn SecretStore>,
    allowlist: Vec<UrlParts>,
    book: Arc<AccountBook>,
}

/// The secret store of this run, or what the passphrase window has to ask
/// before there is one (D392).
enum Secrets {
    /// The store, and the harness allowlist, empty but for the fixture
    /// store's.
    Open(Arc<dyn SecretStore>, Vec<UrlParts>),
    /// No store is open before the user gave a passphrase; or none can be,
    /// and the window says why.
    Passphrase(PassphraseStart),
}

/// Who asks for the secret store.
#[derive(Clone, Copy, PartialEq, Eq)]
enum For {
    /// The app's start, which also sees to what a move of the keys left.
    Start,
    /// A command that reads beside a running kyubi, or none: it changes
    /// nothing.
    Reading,
}

/// Opens or finds the secret store. `wanted` is the setting, which counts
/// only for an installation without accounts (ST-24). With it is what became
/// of the old key file of a move to the keyring (ST-30).
fn choose_secrets(
    build: BuildKind,
    source: RootSource,
    dirs: &Dirs,
    harness: Option<&[String]>,
    wanted: KeyStorage,
    who: For,
) -> Result<(Secrets, OldFileStep), String> {
    let look = |e: std::io::Error| format!("could not look into the data directory: {e}");
    let own = harness.is_none();
    let keyring = keyring_of(source, dirs, own, who)?;
    let mut opens = keyring.is_ok();
    let mut old_file = OldFileStep::Nothing;
    let registry = dirs
        .data
        .join(kyubi_matrix::storage::registry::REGISTRY_FILE)
        .try_exists()
        .map_err(look)?;
    if own && who == For::Start {
        // What a move of the keys left behind, before it is asked where they
        // are (ST-30).
        let place = keyring
            .as_ref()
            .ok()
            .map(|keyring| keyring as &dyn SecretStore);
        old_file = match key_move::see_to_old_file(place, &dirs.data) {
            Ok(step) => step,
            // Locked, for example. The accounts' keys are in it, and it is
            // not asked again: the window says so, and has the way back.
            Err(key_move::OldFileError::Silent) if registry => {
                opens = false;
                OldFileStep::Nothing
            }
            Err(e) => {
                return Err(format!(
                    "could not see to the key file that an earlier move left: {e}; nothing was \
                     changed"
                ));
            }
        };
    }
    let keys_file = kyubi_matrix::storage::key_file_exists(&dirs.data).map_err(look)?;
    let choice = kyubi_core::storage::choose_secret_store(
        build,
        source,
        harness.is_some(),
        kyubi_core::storage::key_storage_at_start(wanted, registry, keys_file),
        opens,
        keys_file,
    );
    let secrets = match choice.store {
        kyubi_core::storage::SecretStore::FixtureFile => fixture_store(dirs, harness)
            .map(|(store, allowlist)| Secrets::Open(store, allowlist))?,
        kyubi_core::storage::SecretStore::OsKeyring => Secrets::Open(
            Arc::new(keyring.map_err(|e| format!("the keyring did not open: {e}"))?),
            Vec::new(),
        ),
        kyubi_core::storage::SecretStore::Passphrase => {
            Secrets::Passphrase(kyubi_core::storage::passphrase_start(keys_file, registry))
        }
    };
    Ok((secrets, old_file))
}

/// The system's keyring with this installation's entries, or why none opens.
/// One under `--data-root` has a state key of its own there (D634), but not
/// a harness root, whose keys are in no keyring (`own` is false).
///
/// # Errors
///
/// When the keyring opens and it cannot be told which entry is this
/// installation's: a start that guessed would take another's key.
fn keyring_of(
    source: RootSource,
    dirs: &Dirs,
    own: bool,
    who: For,
) -> Result<Result<OsKeyring, StoreError>, String> {
    let keyring = OsKeyring::open(kyubi_matrix::storage::KEYRING_SERVICE);
    let Ok(keyring) = keyring else {
        return Ok(keyring);
    };
    if source == RootSource::PlatformDefaults || !own {
        return Ok(Ok(keyring));
    }
    let ours = match who {
        For::Start => keyring.of_installation(&dirs.data),
        For::Reading => keyring.of_installation_as_it_is(&dirs.data),
    };
    match ours {
        Err(e @ (StoreError::File(..) | StoreError::BadName)) => Err(format!(
            "it could not be told which key in the keyring is this folder's: {e}"
        )),
        other => Ok(other),
    }
}

fn open_accounts(
    dirs: &Dirs,
    store: Arc<dyn SecretStore>,
    allowlist: Vec<UrlParts>,
) -> Result<Accounts, String> {
    // Before anything is created in the root: the core may refuse a harness
    // root whose registry the harness did not write, which stays as it is
    // (ST-18).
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
    own_users: OwnUsers,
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
        dirs.config.clone(),
        accounts.allowlist,
        kyubi_net::detect_environment(),
        accounts.book,
    )
    .with_known_servers(Arc::new(move |name: &str| known.know(name)))
    .with_own_users(own_users)
}

/// The fixture credential store in the harness root, and the harness list
/// as URL parts. Only development builds have the store; the core never
/// chooses it in a release build (ST-3).
#[cfg(debug_assertions)]
fn fixture_store(
    dirs: &Dirs,
    harness: Option<&[String]>,
) -> Result<(Arc<dyn SecretStore>, Vec<UrlParts>), String> {
    let store = kyubi_matrix::storage::FileStore::at(&dirs.data.join("fixture-secrets"));
    Ok((Arc::new(store), harness_parts(harness.unwrap_or_default())?))
}

/// The harness file's homeservers as the core compares them.
#[cfg(debug_assertions)]
fn harness_parts(harness: &[String]) -> Result<Vec<UrlParts>, String> {
    harness
        .iter()
        .map(|url| kyubi_matrix::account::url_parts(url, "harness"))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("the harness file names a bad URL: {e}"))
}

#[cfg(not(debug_assertions))]
fn fixture_store(
    _dirs: &Dirs,
    _harness: Option<&[String]>,
) -> Result<(Arc<dyn SecretStore>, Vec<UrlParts>), String> {
    Err("a release build has no fixture credential store".to_owned())
}

/// Moves the data directory out of the roaming folder where it still is
/// there (D792), and gives the directories of this run. A root the user named
/// stays as it is.
#[cfg(windows)]
fn settle_data(dirs: Dirs) -> Result<(Dirs, Option<data_move::Settled>), String> {
    if dirs.root.is_some() {
        return Ok((dirs, None));
    }
    let roaming = platform_directories()?.data_dir().to_path_buf();
    let Some(folders) = data_move::Folders::between(&roaming, &dirs.data) else {
        return Ok((dirs, None));
    };
    let settled = data_move::settle(&folders, &data_move::RealDisk, QUITTING)?;
    let data = settled.data.clone();
    Ok((Dirs { data, ..dirs }, Some(settled)))
}

/// The data directories a kyubi that runs may have: that of `dirs`, and on
/// Windows the one before D792, which one keeps that could not move it.
fn data_places(dirs: &Dirs) -> Vec<PathBuf> {
    let mut places = vec![dirs.data.clone()];
    if cfg!(windows)
        && dirs.root.is_none()
        && let Ok(platform) = platform_directories()
    {
        places.push(platform.data_dir().to_path_buf());
    }
    places
}

/// Makes this process the one kyubi of `data` (D790).
fn hold(data: &Path) -> Result<SoleInstance, String> {
    hold_instance(data, QUITTING).map_err(|e| not_held(&e))
}

/// Why this process is not the one kyubi of a data directory, for the user.
fn not_held(e: &InstanceError) -> String {
    match e {
        InstanceError::Held => "Kyubi is already running. Use the window that is open, or quit \
             it first."
            .to_owned(),
        InstanceError::Io(e) => {
            format!("could not tell whether another Kyubi uses the data directory: {e}")
        }
    }
}

fn main() -> ExitCode {
    #[cfg(target_os = "linux")]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == bus_caller::FLAG)
    {
        return bus_caller::serve();
    }
    // Before anything is read (D632). A debugger has to reach a development
    // build.
    let hardened = (!cfg!(debug_assertions))
        .then(|| kyubi_platform::harden_process(kyubi_platform::Program::App));
    #[cfg(target_os = "linux")]
    if hardened.is_some() {
        bus_caller::use_it();
    }
    // A link comes from outside, so its start is read by a rule of its own
    // and takes no other argument (D711).
    let given: Vec<OsString> = std::env::args_os().skip(1).collect();
    let (link, run) = match links::asked(&given, std::io::stdin()) {
        Ok(links::Asked::Nothing) => (None, parse_args(given)),
        Ok(link) => (Some(link), Ok(Run::App(Args::default()))),
        Err(reason) => (None, Err(reason)),
    };
    // Before anything touches the standard streams, which connecting to a
    // console may replace on Windows: standard input is what tells.
    let waited = match &run {
        Ok(Run::App(args)) if args.again.is_some() => start_again::wait(),
        _ => Ok(()),
    };
    connect_console();
    let args = match run {
        Ok(Run::App(args)) => args,
        Ok(Run::Logs(command)) => return log_files::run(command),
        Ok(Run::Reports(command)) => return reports::command::run(command),
        Ok(Run::Config { data_root, command }) => return config::run(data_root, command),
        Err(reason) => return refuse(&reason),
    };
    if let Err(e) = waited {
        return refuse(&format!(
            "could not tell whether the Kyubi before this one has ended: {e}"
        ));
    }
    let build = build_kind();
    let (source, dirs) = match choose_dirs(build, args.data_root) {
        Ok(dirs) => dirs,
        Err(reason) => return refuse(&reason),
    };
    // Read once: the store's choice, the network policy and the automation
    // gate go by one list.
    let harness = match dirs.root.as_deref().map(read_harness).transpose() {
        Ok(harness) => harness.flatten(),
        Err(reason) => return refuse(&reason),
    };
    // The gate as for a root with no account, before the accounts are
    // opened: a start it refuses whatever the root holds creates and moves
    // nothing there. It is asked again with the accounts below.
    if let Err(reason) = start_gate(
        build,
        args.automation,
        source,
        dirs.root.as_ref(),
        harness.as_deref(),
        &[],
    ) {
        return refuse(&reason);
    }
    // Where a kyubi that runs may have its data.
    let places = data_places(&dirs);
    let hands_over = takes_part(source, args.automation);
    let brought = match link {
        // Only a development build has a variable that names another root.
        Some(_) if !hands_over => {
            return refuse("a link is opened only by a Kyubi on its usual folders");
        }
        Some(links::Asked::Pass(link)) => {
            return match links::pass_on(&places, link) {
                Ok(()) => ExitCode::SUCCESS,
                Err(reason) => refuse(&reason),
            };
        }
        Some(links::Asked::Open(link)) => Some(Brought::Link(link)),
        Some(links::Asked::Nothing) | None => args.choose.then_some(Brought::Profiles),
    };
    // At once, where a kyubi runs that can take it. Otherwise this start goes
    // on, and is the one (D1340).
    if hands_over
        && let Some(wish @ Brought::Profiles) = &brought
        && links::give(&places, wish, Duration::ZERO)
    {
        return ExitCode::SUCCESS;
    }
    // Before anything may look into the data directory or make it: where it
    // is, is not known before (D792).
    #[cfg(windows)]
    let (dirs, settled) = match settle_data(dirs) {
        Ok(settled) => settled,
        // A kyubi that runs on the folder that is to move has it.
        Err(_running)
            if hands_over
                && brought
                    .as_ref()
                    .is_some_and(|b| links::give(&places, b, links::NOT_BUSY)) =>
        {
            return ExitCode::SUCCESS;
        }
        Err(reason) => return refuse(&reason),
    };
    // From here on this is the one kyubi of the data directory, until it
    // ends: nothing below may read or write there beside another (D790).
    let held = match &brought {
        Some(what) if hands_over => links::hold_or_give(&dirs.data, what),
        _ => hold(&dirs.data).map(Some),
    };
    let instance = match held {
        Ok(Some(instance)) => instance,
        // The kyubi that runs has it.
        Ok(None) => return ExitCode::SUCCESS,
        Err(reason) => return refuse(&reason),
    };
    let (way_in, incoming) = links::WayIn::open(source, args.automation, &dirs.data, brought);
    // Before anything in them is read (D633). A harness root holds test
    // accounts, and is left as it is.
    let findings = if harness.is_some() {
        Vec::new()
    } else {
        match folders::check(&dirs) {
            Ok(findings) => findings,
            Err(reason) => return refuse(&reason),
        }
    };
    // The settings, with the command line's values, before any account: a
    // bad `--set` refuses the start, and the log filter reads them.
    let mut settings = match load_settings(&dirs.config) {
        Ok(settings) => settings,
        Err(reason) => return refuse(&reason),
    };
    // What cannot be edited keeps the old settings, which `kyubi config check`
    // then calls unknown (D566).
    let _vim = settings.fold_old_keys();
    if let Err(reason) = apply_sets(&mut settings, &args.sets) {
        return refuse(&reason);
    }

    let secrets = key_storage(&settings).and_then(|wanted| {
        choose_secrets(build, source, &dirs, harness.as_deref(), wanted, For::Start)
    });
    let (secrets, old_file) = match secrets {
        Ok(chosen) => chosen,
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
    // else `advanced.logs.filter`. The flag is `--set advanced.logs.filter=` or its shorthand
    // `--log-filter`, which the store holds in its command-line layer, so for
    // the flag and the setting alike the filter is `advanced.logs.filter` as the store
    // resolves it: the flag's value, unless a policy file locks the setting
    // (SR-22). No source can turn the redactor off: it runs before the
    // filter keeps a record.
    let rust_log = if cfg!(debug_assertions) {
        std::env::var("RUST_LOG")
            .ok()
            .or_else(|| args.automation.then(|| AUTOMATION_LOG.to_owned()))
    } else {
        None
    };
    let flag = args.sets.iter().any(|(key, _)| key == LOG_FILTER);
    let directives = match kyubi_core::logs::choose_filter(build, flag, rust_log.is_some()) {
        kyubi_core::logs::FilterSource::Environment => rust_log.unwrap_or_default(),
        kyubi_core::logs::FilterSource::Flag | kyubi_core::logs::FilterSource::Setting => {
            match resolved_log_filter(&settings) {
                Ok(directives) => directives,
                Err(reason) => return refuse(&reason),
            }
        }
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
    // Behind a reload handle, so the log view can set `advanced.logs.filter` for the
    // session (Q361, D108).
    let (filter, filter_handle) = tracing_subscriber::reload::Layer::new(filter);
    let reloader = Rc::new(logs::Reloader::new(
        filter_handle.clone(),
        directives.clone(),
    ));
    // The layer reads the user's own accounts, which the account manager
    // lists once it has read them (D772).
    let own_users = OwnUsers::new();
    let layer = logs::RingLayer::new(
        redactor.clone(),
        ring.clone(),
        filter_handle,
        own_users.clone(),
    );
    let repeats = layer.repeats();
    let layer = tracing_subscriber::Layer::with_filter(layer, logs::AccountSpans(filter));
    if tracing_subscriber::registry()
        .with(layer)
        .try_init()
        .is_err()
    {
        return refuse("a logging subscriber was already installed");
    }
    if let Some(got) = hardened {
        tracing::info!(
            name: log_events::PROCESS_HARDENED,
            no_dumps = got.no_dumps,
            closed_to_others = got.closed_to_others,
            no_foreign_libraries = got.no_foreign_libraries
        );
    }
    // The redactor has the first key, and the others share its pages: the next
    // are asked for after some eighty accounts.
    if !kyubi_platform::secret_mem::all_locked() {
        tracing::warn!(name: log_events::KEYS_NOT_LOCKED, "keys may be paged out");
    }
    way_in.log();
    for found in findings {
        tracing::warn!(
            name: log_events::FOLDER_CHECKED,
            folder = found.folder,
            outcome = found.outcome
        );
    }
    log_leftover(match old_file {
        OldFileStep::Nothing => None,
        OldFileStep::PutBack => Some("put_back"),
        OldFileStep::Delete => Some("deleted"),
    });
    let writing = match repeats
        .start()
        .and_then(|saying| log_files::LogFiles::start(ring.clone(), saying, &dirs.cache))
    {
        Ok(writing) => Rc::new(std::cell::RefCell::new(writing)),
        Err(e) => return refuse(&format!("could not start the log's threads: {e}")),
    };
    // On the window's thread, which it is to look at (D1160).
    let recording = match reports::Recording::start(ring.clone(), &dirs.cache) {
        Ok(recording) => recording,
        Err(e) => return refuse(&format!("could not start the recorder of freezes: {e}")),
    };
    recording.hook_panics();

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => return refuse(&format!("could not start the async runtime: {e}")),
    };
    let handle = runtime.handle().clone();
    // The linked feature modules, frozen and checked for duplicates
    // before the window opens: a refusal names every clash.
    // The check compares the modules' bindings with those of the default
    // keymap that the settings ask for.
    let keys = kyubi_ui::keymap::resolved(&settings);
    let modules = match kyubi_ui::features::linked(cfg!(debug_assertions), keys) {
        Ok(modules) => modules,
        Err(reason) => return refuse(&reason),
    };
    // Before any key is there: a text that a crash left needs none to go
    // (D622).
    if kyubi_settings::edit_dir::clean(&dirs.cache).is_err() {
        tracing::warn!(
            name: log_events::CONFIG_TEXTS_NOT_DELETED,
            "texts of settings left by an earlier run not deleted"
        );
    }
    let start = Start {
        build,
        automation: args.automation,
        source,
        dirs,
        harness,
        runtime: handle.clone(),
        redactor,
        own_users,
        log_files: writing.borrow().files(),
        recorder: recording.recorder(),
        modules,
        presence,
        profile: args.profile,
        in_front: args.again != Some(Again::LockedItself),
    };
    // What can be opened now is opened before the window, so that a start
    // that fails says so and ends without one. With a passphrase it is
    // opened once the window for it has the keys.
    let (ask, note) = match args.again.filter(|_| start.harness.is_none()) {
        Some(again) => ask_again(again, &secrets, start.source, &start.dirs),
        None => (None, None),
    };
    let ready = match (ask, secrets) {
        (None, Secrets::Open(store, allowlist)) => match start.open(settings, store, allowlist) {
            Ok(opened) => Ready::Opened(Box::new(opened)),
            Err(reason) => return refuse(&reason),
        },
        (Some(ask), _) => Ready::Locked(ask, note, Box::new(start), Box::new(settings)),
        (None, Secrets::Passphrase(ask)) => {
            Ready::Locked(Ask::Start(ask), note, Box::new(start), Box::new(settings))
        }
    };
    let mut ready = Some(ready);
    let mut incoming = Some(incoming);
    let left = Rc::new(Left::default());
    left.recording.replace(Some(recording));
    #[cfg(windows)]
    if let Some(settled) = &settled {
        settled.log();
        left.say.set(settled.behind.map(data_move::Behind::text));
    }
    let left_in_app = Rc::clone(&left);
    let writing_in_app = Rc::clone(&writing);
    // An automation session leaves the machine's notification state alone:
    // no identity, no toast, no history cleared (kyubi_ui::notify). Only a
    // development build with the `automation` feature gets here with an
    // endpoint, and only when the core admitted it (AG-1 to AG-4). Which
    // delivery a session gets is the core's answer (NT-19, D64).
    let delivery = kyubi_ui::notify::Delivery::for_session(args.automation);
    let app = gpui::Application::with_platform(kyubi_ui::platform::with_emoji_faces(
        gpui_platform::current_platform(false),
    ))
    .with_assets(kyubi_ui::assets::Assets);
    app.run(move |cx: &mut gpui::App| {
        kyubi_ui::init(cx, delivery, keys);
        gpui_tokio::init_from_handle(cx, handle.clone());
        contrast::watch(cx);
        window_looks::watch(cx);
        // Quitting ends the process on macOS (`terminate:`), and what follows
        // `run` below never happens there: it is done here. GPUI waits 200 ms
        // for its hooks. The accounts write the last drafts in the first 150,
        // and are ended then. One poll of a hook is never cut short, so that
        // has the time it needs.
        if cfg!(target_os = "macos") {
            let left = Rc::clone(&left_in_app);
            cx.on_app_quit(move |cx| {
                let (left, writing) = (Rc::clone(&left), Rc::clone(&writing_in_app));
                let drafts = cx.background_executor().timer(Duration::from_millis(150));
                async move {
                    drafts.await;
                    if let Some(manager) = left.manager.get() {
                        manager.end();
                    }
                    left.end_recording();
                    writing.borrow_mut().end();
                }
            })
            .detach();
        }
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        launcher::install(cx);
        icon_menu::install(source, args.automation, cx);
        cx.set_global(kyubi_ui::logs::LogRingGlobal(ring.clone()));
        if let Some(user) = directories::UserDirs::new() {
            let folder = user.download_dir().unwrap_or_else(|| user.home_dir());
            cx.set_global(kyubi_ui::workspace::SaveFolder(folder.to_path_buf()));
        }
        if let Some(plays) = plays_files() {
            cx.set_global(plays);
        }
        cx.set_global(kyubi_ui::logs::FilterReloadGlobal(Rc::clone(&reloader) as _));
        // Before the passphrase window, behind which they wait.
        if let Some(brought) = incoming.take() {
            kyubi_ui::take_brought(brought.first, brought.more, cx);
        }
        match ready.take() {
            Some(Ready::Opened(opened)) => opened.show(&left_in_app, None, cx),
            Some(Ready::Locked(ask, note, start, settings)) => {
                unlock(ask, note, *start, *settings, &left_in_app, cx);
            }
            None => {}
        }
    });
    if let Some(manager) = left.manager.get() {
        manager.end();
    }
    drop(runtime);
    left.end_recording();
    // So that the file has what the end of the accounts logged.
    writing.borrow_mut().end();
    // The next kyubi's way in may have the same name.
    drop(way_in);
    // The accounts have ended, so the next kyubi may have the data.
    drop(instance);
    #[cfg(windows)]
    drop(settled);
    if left.failed.get() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// Writes the schemas that a text editor reads beside the settings and the
/// keymap files, off the main thread. A start without them works as well, so
/// a failure is only logged.
fn write_schemas(config: PathBuf, cx: &gpui::App) {
    cx.background_executor()
        .spawn(async move {
            if let Err(failed) = config::write_schemas(&config) {
                tracing::warn!(name: log_events::CONFIG_SCHEMAS_NOT_WRITTEN, why = failed.why);
            }
        })
        .detach();
}

/// What the application leaves for the end of the process.
#[derive(Default)]
struct Left {
    /// Whether the start failed after the application began to run.
    failed: std::cell::Cell<bool>,
    /// The accounts, once they are shown; ended as kyubi quits.
    manager: std::cell::OnceCell<Arc<Manager>>,
    /// What the window says once it is open.
    say: std::cell::Cell<Option<&'static str>>,
    /// The recorder of freezes and panics.
    recording: std::cell::RefCell<Option<reports::Recording>>,
}

impl Left {
    /// Ends the recorder's threads, once what it has to write is written.
    fn end_recording(&self) {
        if let Some(mut recording) = self.recording.take() {
            recording.end();
        }
    }
}

/// The start, ready but for the secret store.
struct Start {
    build: BuildKind,
    automation: bool,
    source: RootSource,
    dirs: Dirs,
    harness: Option<Vec<String>>,
    runtime: tokio::runtime::Handle,
    redactor: logs::Redactor,
    own_users: OwnUsers,
    log_files: log_files::LogFiles,
    recorder: reports::Recorder,
    modules: kyubi_feature_api::registry::Modules,
    presence: kyubi_ui::WindowPresence,
    /// The profile `--profile` names (D134).
    profile: Option<String>,
    /// Whether the passphrase window comes to the front.
    in_front: bool,
}

/// The start with its accounts opened: what the main window needs.
struct Opened {
    /// The configuration directory.
    config: PathBuf,
    data: PathBuf,
    cache: PathBuf,
    manager: Arc<Manager>,
    settings: Settings,
    lookups:
        tokio::sync::mpsc::UnboundedReceiver<kyubi_matrix::account::room_settings::RoomRequest>,
    automation: Option<StartEndpoint>,
    runtime: tokio::runtime::Handle,
    log_files: log_files::LogFiles,
    modules: kyubi_feature_api::registry::Modules,
    presence: kyubi_ui::WindowPresence,
    /// The profile `--profile` names (D134).
    profile: Option<String>,
    /// Where the keys are, for a start that can lock and move them.
    keys: Option<kyubi_core::storage::SecretStore>,
    /// Where the directories come from, and whether this is an automation
    /// session: who may register for links (D712).
    from: (RootSource, bool),
}

/// How far the start got before the application runs.
enum Ready {
    /// The main window can open.
    Opened(Box<Opened>),
    /// The passphrase window comes first.
    Locked(Ask, Option<&'static str>, Box<Start>, Box<Settings>),
}

impl Start {
    /// Opens the accounts with `store` and builds what the main window
    /// needs.
    fn open(
        self,
        mut settings: Settings,
        store: Arc<dyn SecretStore>,
        allowlist: Vec<UrlParts>,
    ) -> Result<Opened, String> {
        let Self {
            build,
            automation,
            source,
            dirs,
            harness,
            runtime,
            redactor,
            own_users,
            log_files,
            recorder,
            modules,
            presence,
            profile,
            in_front: _,
        } = self;
        let from = (source, automation);
        // An automation session's process is its driver's: nothing in it
        // starts another.
        let keys = (!automation && harness.is_none()).then(|| store.kind());
        let accounts = open_accounts(&dirs, store, allowlist)?;
        if let Ok(Some(state)) = StateKey::read(accounts.store.as_ref()) {
            log_files.unlocked(&state);
            recorder.unlocked(&state);
        }
        // The homeservers of the accounts stored in the root, for the gate
        // (AG-1: no stored account outside the harness allowlist). Each
        // account resolves its settings with its own profile and network
        // policy (D37), and the profiles there are include every account's
        // (D241).
        let registry = accounts.book.registry().map_err(|e| e.to_string())?;
        let stored: Vec<String> = registry
            .accounts
            .into_iter()
            .map(|e| {
                settings.set_account(
                    &e.acct.to_string(),
                    AccountInfo {
                        profile: e.profile,
                        network: e.network.kind(),
                    },
                );
                e.homeserver
            })
            .collect();
        if let Some(name) = &profile
            && kyubi_ui::stage::refuses_launch(name, &settings)
        {
            return Err("--profile names no profile there is".to_owned());
        }
        let automation = start_gate(
            build,
            automation,
            source,
            dirs.root.as_ref(),
            harness.as_deref(),
            &stored,
        )?;
        // Not before the gate: a start it refuses leaves the root as it was.
        folders::make(&dirs).map_err(|e| format!("could not create Kyubi's folders: {e}"))?;
        // After the gate, since this moves the accounts' old plain settings
        // files into their sealed place (D620). Until now each account had
        // its safest settings, which nothing above reads.
        settings
            .open_accounts(Arc::new(vault::BookVault(Arc::clone(&accounts.book))))
            .map_err(|e| format!("the accounts' settings could not be read: {e}"))?;
        let detect_environment = resolved_detect_environment(&settings)?;
        let by_profile = profile_settings(&settings)?;
        let tor = tor_service(&settings, &dirs, runtime.clone())?;
        // Room-scope settings lookups: the actors send them, the window
        // answers them against its settings store (D54).
        let (sender, lookups) =
            kyubi_matrix::account::room_settings::RoomSettingsLookups::channel();
        let manager = by_profile.into_iter().fold(
            account_manager(accounts, &dirs, runtime.clone(), &redactor, own_users),
            |manager, (profile, resolved)| manager.with_profile(&profile, resolved),
        );
        let manager = match tor {
            Some(tor) => manager.with_tor(tor),
            None => manager,
        };
        let manager = Arc::new(
            manager
                .with_detect_environment(detect_environment)
                .with_room_settings(sender)
                .with_decoder(picture_decoder())
                // The window tells the pool `security.key_pool.enabled` for each
                // profile (kyubi-ui, when an account starts and after a
                // settings write).
                .with_key_pool(kyubi_matrix::key_pool::KeyPool::new()),
        );
        Ok(Opened {
            config: dirs.config,
            data: dirs.data,
            cache: dirs.cache,
            manager,
            settings,
            lookups,
            automation,
            runtime,
            log_files,
            modules,
            presence,
            profile,
            keys,
            from,
        })
    }
}

impl Opened {
    /// Opens the main window, and closes `before`, the passphrase window,
    /// once it is open: the last window's end is the application's.
    fn show(self, left: &Rc<Left>, before: Option<gpui::AnyWindowHandle>, cx: &mut gpui::App) {
        let Self {
            config,
            data,
            cache,
            manager,
            settings,
            lookups,
            automation,
            runtime,
            log_files,
            modules,
            presence,
            profile,
            keys,
            from,
        } = self;
        if let Some(store) = keys {
            cx.set_global(KeysGlobal {
                store,
                restart: Rc::new(start_again::start),
            });
        }
        let _first = left.manager.set(Arc::clone(&manager));
        cx.set_global(kyubi_ui::accounts::AccountsGlobal(manager));
        cx.set_global(kyubi_ui::settings::SettingsGlobal(settings));
        cx.set_global(ProfileSettingsGlobal(Rc::new(settings_of_profile)));
        follow_log_setting(log_files, cx);
        if let Some(recording) = left.recording.borrow_mut().as_mut() {
            reports::watch(recording, cx);
        }
        links::follow(from.0, from.1, cx);
        room_settings::serve(lookups, cx);
        // The linked feature modules, frozen, with their default bindings
        // bound after the core's (features-and-mscs.md, Build tier).
        kyubi_ui::features::install(modules, cx);
        kyubi_ui::keymap::follow(cx);
        kyubi_ui::decoding::follow(cx);
        // Every built-in binding is made; the user's come after them (D531).
        kyubi_ui::keymap::user::install(Some(config.clone()), cx);
        kyubi_ui::live_files::install(cx);
        kyubi_ui::theme::live::install(cx);
        kyubi_ui::sealed_files::install(&data, cx);
        kyubi_ui::text_edit::install(&cache, cx);
        write_schemas(config, cx);
        // GPUI opens the window on the executor's next turn; the rest of
        // the start follows once it is open.
        let opening = kyubi_ui::open_main_window(cx, presence, profile.as_deref());
        let left = Rc::clone(left);
        cx.spawn(async move |cx| {
            let opened = opening.await;
            cx.update(|cx| {
                window_opened(opened, automation, &runtime, presence, &left, cx);
                if let Some(before) = before {
                    let _gone = before.update(cx, |_, window, _| window.remove_window());
                }
            });
        })
        .detach();
    }
}

/// Has the log files follow `advanced.logs.to_file`, now and as it changes. A
/// value that does not resolve writes none.
fn follow_log_setting(files: log_files::LogFiles, cx: &mut gpui::App) {
    let apply = move |cx: &mut gpui::App| {
        let settings = &cx.global::<kyubi_ui::settings::SettingsGlobal>().0;
        files.set_to_file(
            application_group::<kyubi_settings::groups::Log>(settings)
                .is_ok_and(|logs| logs.to_file),
        );
    };
    apply(cx);
    cx.observe_global::<kyubi_ui::settings::SettingsGlobal>(apply)
        .detach();
}

/// Logs what became of what a move of the keys left behind (D634).
fn log_leftover(step: Option<&'static str>) {
    if let Some(step) = step {
        log_events::ended!(
            step != "failed", info | warn,
            name: log_events::KEYS_LEFTOVER,
            step
        );
    }
}

/// Whether a list of accounts is there, or cannot be looked for.
fn registry_exists(dirs: &Dirs) -> bool {
    dirs.data
        .join(kyubi_matrix::storage::registry::REGISTRY_FILE)
        .try_exists()
        .unwrap_or(true)
}

/// What the passphrase window asks for after kyubi started again for `again`
/// (D634), and what it says at first. Nothing where the start goes on as any
/// other: after a lock, or where the keys are no longer where they were.
fn ask_again(
    again: Again,
    secrets: &Secrets,
    source: RootSource,
    dirs: &Dirs,
) -> (Option<Ask>, Option<&'static str>) {
    match (again, secrets) {
        (Again::Set, Secrets::Open(keyring, _)) => {
            let state = StateKey::read(keyring.as_ref()).ok();
            if matches!(state, Some(None)) && !registry_exists(dirs) {
                // Nothing was stored yet, so there is nothing to move.
                return (Some(Ask::Start(PassphraseStart::AskNew)), None);
            }
            let accounts = state
                .flatten()
                .and_then(|state| Registry::load(&dirs.data, &state).ok())
                .map(|registry| registry.map_or_else(Vec::new, |registry| registry.accounts));
            // A list that does not open has the ordinary start say why.
            let ask = accounts.map(|accounts| Ask::Protect {
                keyring: Arc::clone(keyring),
                accounts: accounts.iter().map(|entry| entry.acct).collect(),
            });
            (ask, None)
        }
        (Again::Change, Secrets::Passphrase(PassphraseStart::AskExisting)) => {
            (Some(Ask::Change), None)
        }
        (Again::UseKeyring, Secrets::Passphrase(PassphraseStart::AskExisting)) => {
            match keyring_of(source, dirs, true, For::Start) {
                Ok(Ok(keyring)) => {
                    let keyring = Arc::new(keyring);
                    (Some(Ask::ToKeyring { keyring }), None)
                }
                Ok(Err(_)) | Err(_) => (
                    None,
                    Some(
                        "The system's keyring did not open, so your keys stay behind the passphrase.",
                    ),
                ),
            }
        }
        _ => (None, None),
    }
}

/// Deletes what moves of the keys left elsewhere, now that the passphrase has
/// opened them: an old key file (ST-30), and the copies in the keyring
/// (ST-25). Those on a thread of its own: the keyring may ask the user
/// something first.
fn forget_copies(store: &Arc<PassphraseStore>, source: RootSource, dirs: &Dirs) {
    match key_move::see_to_old_file_beside(store, &dirs.data) {
        Ok(OldFileStep::Delete) => log_leftover(Some("deleted")),
        Ok(OldFileStep::Nothing | OldFileStep::PutBack) => {}
        // It stays, and is asked about again at the next start.
        Err(_) => log_leftover(Some("failed")),
    }
    if !key_move::forgetting_owed(&dirs.data) {
        return;
    }
    let (store, dirs) = (Arc::clone(store), dirs.clone());
    let begun = std::thread::Builder::new()
        .name("keyring".to_owned())
        .spawn(move || {
            if let Ok(Ok(keyring)) = keyring_of(source, &dirs, true, For::Start) {
                let _outcome = key_move::forget(&store, &keyring, &dirs.data);
            }
            let forgotten = !key_move::forgetting_owed(&dirs.data);
            log_leftover(Some(if forgotten { "forgotten" } else { "failed" }));
        });
    if begun.is_err() {
        log_leftover(Some("failed"));
    }
}

/// Opens the passphrase window (D392, D634), and goes on with `start` once it
/// has the keys. Where the core refuses, the window says why, and the start
/// has failed when it closes.
fn unlock(
    ask: Ask,
    note: Option<&'static str>,
    start: Start,
    settings: Settings,
    left: &Rc<Left>,
    cx: &mut gpui::App,
) {
    if matches!(ask, Ask::Start(PassphraseStart::Refuse)) {
        let _reported = refuse(
            "the keyring did not open, and the keys of the accounts here are in it; \
             nothing was changed",
        );
        left.failed.set(true);
    }
    // The window looks as the settings say; the start takes them back.
    cx.set_global(kyubi_ui::settings::SettingsGlobal(settings));
    let own: Rc<std::cell::Cell<Option<gpui::AnyWindowHandle>>> = Rc::default();
    let before = Rc::clone(&own);
    let left_later = Rc::clone(left);
    let in_front = start.in_front;
    let data = start.dirs.data.clone();
    let opening = kyubi_ui::unlock::open_window(
        ask,
        note,
        data,
        move |unlocked, cx| {
            let store: Arc<dyn SecretStore> = match unlocked {
                Unlocked::File(store) => {
                    forget_copies(&store, start.source, &start.dirs);
                    store
                }
                Unlocked::Keyring(keyring) => keyring,
                Unlocked::StartedOver => {
                    if let Err(e) = start_again::start(Again::StartedOver, false) {
                        let _reported = refuse(&format!("could not start again: {e}"));
                        left_later.failed.set(true);
                    }
                    cx.quit();
                    return;
                }
            };
            let settings = cx.remove_global::<kyubi_ui::settings::SettingsGlobal>().0;
            match start.open(settings, store, Vec::new()) {
                Ok(opened) => {
                    // It may have begun as a start that was refused.
                    left_later.failed.set(false);
                    opened.show(&left_later, before.take(), cx);
                }
                Err(reason) => {
                    let _reported = refuse(&reason);
                    left_later.failed.set(true);
                    cx.quit();
                }
            }
        },
        cx,
    );
    let left = Rc::clone(left);
    cx.spawn(async move |cx| match opening.await {
        Ok(window) => {
            own.set(Some(window.into()));
            if in_front {
                cx.update(|cx| cx.activate(true));
            }
        }
        Err(e) => {
            let _reported = refuse(&format!("could not open the window: {e}"));
            left.failed.set(true);
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}

/// The rest of the start, once the window is open (or failed to open).
fn window_opened(
    opened: anyhow::Result<kyubi_ui::MainWindow>,
    automation: Option<StartEndpoint>,
    handle: &tokio::runtime::Handle,
    presence: kyubi_ui::WindowPresence,
    left: &Left,
    cx: &mut gpui::App,
) {
    match opened {
        Ok((window, stage)) => {
            // A resume or a network change wakes every account (D107).
            wakes::watch(&stage, cx);
            locking::watch(window.into(), &stage, cx);
            if let Some(recording) = left.recording.borrow_mut().as_mut() {
                reports::tell(recording, &stage, cx);
            }
            if let Some(text) = left.say.take() {
                stage
                    .read(cx)
                    .workspace()
                    .clone()
                    .update(cx, |workspace, cx| {
                        workspace.say_failed(text, cx);
                    });
            }
            if let Some(start) = automation
                && let Err(e) = start(window.into(), stage, handle, cx)
            {
                let _reported = refuse(&format!("the automation endpoint did not start: {e}"));
                left.failed.set(true);
                cx.quit();
            }
            if presence == kyubi_ui::WindowPresence::Shown {
                cx.activate(true);
            }
        }
        Err(e) => {
            let _reported = refuse(&format!("could not open the window: {e}"));
            left.failed.set(true);
            cx.quit();
        }
    }
}

/// What starts the endpoint once the window exists.
type StartEndpoint = Box<
    dyn FnOnce(
        gpui::AnyWindowHandle,
        gpui::Entity<kyubi_ui::Stage>,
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
    harness: Option<&[String]>,
    stored: &[String],
) -> Result<Option<StartEndpoint>, String> {
    if !flag {
        return Ok(None);
    }
    let harness = harness.map(harness_parts).transpose()?;
    // A stored homeserver that is no URL with a host is on no allowlist.
    let stored: Vec<Option<UrlParts>> = stored
        .iter()
        .map(|url| kyubi_matrix::account::url_parts(url, "homeserver").ok())
        .collect();
    let permit =
        kyubi_core::dirs::automation_may_start(build, flag, source, harness.as_deref(), &stored)
            .map_err(|refusal| format!("the automation endpoint may not start: {refusal:?}"))?;
    let root = root
        .cloned()
        .ok_or("the automation endpoint needs a data-root override")?;
    let reveal = kyubi_automation::RevealInputs {
        root: source,
        harness: harness.unwrap_or_default(),
    };
    Ok(Some(Box::new(move |window, stage, handle, cx| {
        kyubi_automation::start(permit, &root, handle, window, stage, reveal, cx)
    })))
}

#[cfg(not(feature = "automation"))]
fn start_gate(
    _build: BuildKind,
    flag: bool,
    _source: RootSource,
    _root: Option<&PathBuf>,
    _harness: Option<&[String]>,
    _stored: &[String],
) -> Result<Option<StartEndpoint>, String> {
    if flag {
        return Err(
            "this build has no automation endpoint; build with `just automation-build`".to_owned(),
        );
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The default profile's context.
    fn window_context() -> Context<'static> {
        Context::Window {
            profile: kyubi_core::settings::DEFAULT_PROFILE,
        }
    }

    /// B621: only the settings are in the folder that a domain copies to a
    /// server.
    #[cfg(windows)]
    #[test]
    fn the_data_directory_does_not_roam() {
        let platform = kyubi_core::dirs::choose_root(BuildKind::Release, false, false);
        let dirs = directories(platform, None, None).expect("the platform's folders");
        let roaming = std::env::var_os("APPDATA").expect("the roaming folder");
        assert!(dirs.config.starts_with(&roaming));
        assert!(!dirs.data.starts_with(&roaming));
        assert!(!dirs.cache.starts_with(&roaming));
    }

    fn parse(words: &[&str]) -> Result<Run, String> {
        parse_args(words.iter().map(OsString::from))
    }

    fn sets(words: &[&str]) -> Vec<(String, String)> {
        match parse(words) {
            Ok(Run::App(args)) => args.sets,
            other => panic!("not the app's arguments: {other:?}"),
        }
    }

    /// D34: `--log-filter` is `--set advanced.logs.filter=`'s shorthand, and `--set`
    /// repeats; values keep their `=` and their spaces.
    #[test]
    fn set_and_its_log_filter_shorthand() {
        assert_eq!(
            sets(&[
                "--set",
                "writing.composer.send_key=ctrl-enter",
                "--log-filter",
                "debug",
                "--set",
                "advanced.logs.filter=warn,kyubi=trace a",
            ]),
            [
                (
                    "writing.composer.send_key".to_owned(),
                    "ctrl-enter".to_owned()
                ),
                ("advanced.logs.filter".to_owned(), "debug".to_owned()),
                (
                    "advanced.logs.filter".to_owned(),
                    "warn,kyubi=trace a".to_owned()
                ),
            ]
        );
        let _refused = parse(&["--set", "=x"]).unwrap_err();
        let _refused = parse(&["--set", "novalue"]).unwrap_err();
        let _refused = parse(&["--set"]).unwrap_err();
    }

    /// D1340: the list of profiles is a start of its own, which no profile's
    /// name goes with.
    #[test]
    fn a_start_at_the_list_of_profiles() {
        let chooses = |words: &[&str]| match parse(words) {
            Ok(Run::App(args)) => Some(args.choose),
            Ok(_) | Err(_) => None,
        };
        assert_eq!(chooses(&[]), Some(false));
        assert_eq!(chooses(&["--choose-profile"]), Some(true));
        assert_eq!(
            chooses(&["--data-root", "x", "--choose-profile"]),
            Some(true)
        );
        assert_eq!(chooses(&["--choose-profile", "--profile", "work"]), None);
        assert_eq!(chooses(&["--profile", "work", "--choose-profile"]), None);
        assert_eq!(chooses(&["--choose-profile", "config", "path"]), None);
        let beside_a_link = [
            "--open-link",
            "matrix:r/tea:example.org",
            "--choose-profile",
        ];
        let args: Vec<OsString> = beside_a_link.iter().map(OsString::from).collect();
        assert!(links::asked(&args, std::io::empty()).is_err());
    }

    /// A `--set` reaches the store's command-line layer and wins over the
    /// application file; an unknown key or a value of the wrong type
    /// refuses the start, naming the key and not the value.
    #[test]
    fn sets_go_to_the_command_line_layer() {
        let dir = std::env::temp_dir().join(format!("kyubi-sets-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a temp dir");
        std::fs::write(
            dir.join("settings.jsonc"),
            "{ \"advanced.logs.filter\": \"error\" }\n",
        )
        .expect("an application file");
        let mut settings = load_settings(&dir).expect("the store loads");
        assert_eq!(resolved_log_filter(&settings), Ok("error".to_owned()));
        apply_sets(
            &mut settings,
            &[("advanced.logs.filter".to_owned(), "debug".to_owned())],
        )
        .expect("the set applies");
        assert_eq!(resolved_log_filter(&settings), Ok("debug".to_owned()));
        let unknown = apply_sets(&mut settings, &[("no.such".to_owned(), "x".to_owned())]);
        assert!(unknown.is_err_and(|e| e.contains("no.such")));
        let wrong = apply_sets(
            &mut settings,
            &[(
                "messages.timeline.show_membership_events".to_owned(),
                "secret-ish".to_owned(),
            )],
        );
        assert!(wrong.is_err_and(|e| !e.contains("secret-ish")));
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// The names of all files and directories under `root`, with each
    /// file's bytes.
    fn tree(root: &Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
        let mut found = Vec::new();
        let mut left = vec![root.to_owned()];
        while let Some(dir) = left.pop() {
            for entry in std::fs::read_dir(&dir).expect("a directory") {
                let path = entry.expect("an entry").path();
                if path.is_dir() {
                    left.push(path.clone());
                    found.push((path, None));
                } else {
                    let bytes = std::fs::read(&path).expect("a file");
                    found.push((path, Some(bytes)));
                }
            }
        }
        found.sort();
        found
    }

    /// Directories under a scratch root of the test `name`, emptied.
    fn scratch_root(name: &str) -> (PathBuf, Dirs) {
        let root = std::env::temp_dir().join(format!("kyubi-{name}-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("a temp dir");
        let dirs = Dirs {
            root: Some(root.clone()),
            config: root.join("config"),
            data: root.join("data"),
            cache: root.join("cache"),
        };
        (root, dirs)
    }

    /// The accounts of a development build's root, with the store the start
    /// chooses for it.
    #[cfg(debug_assertions)]
    fn open_with_harness(dirs: &Dirs, harness: Option<&[String]>) -> Result<Accounts, String> {
        let wanted = KeyStorage::Keyring;
        let build = BuildKind::Development;
        match choose_secrets(build, RootSource::Flag, dirs, harness, wanted, For::Start)?.0 {
            Secrets::Open(store, allowlist) => open_accounts(dirs, store, allowlist),
            Secrets::Passphrase(_) => Err("a harness root asks for no passphrase".to_owned()),
        }
    }

    /// Bug B65: a harness file placed in a root that held accounts before
    /// refuses the start, and the root stays as it was, byte for byte. A
    /// root of the harness's own opens, and opens again with its accounts.
    #[test]
    #[cfg(debug_assertions)]
    fn a_harness_file_beside_another_registry_changes_nothing() {
        let harness = r#"{ "homeservers": ["http://127.0.0.1:20123"] }"#;
        let (root, dirs) = scratch_root("planted-harness");
        std::fs::create_dir_all(&dirs.data).expect("the data directory");
        std::fs::write(dirs.data.join("accounts.enc"), b"sealed elsewhere").expect("a registry");
        std::fs::write(root.join("harness.json"), harness).expect("a harness file");
        let list = read_harness(&root).expect("it reads");
        let before = tree(&root);
        let refused = open_with_harness(&dirs, list.as_deref());
        assert!(refused.is_err_and(|e| e.contains("nothing in it was changed")));
        assert_eq!(tree(&root), before);
        let _removed = std::fs::remove_dir_all(&root);

        let (root, dirs) = scratch_root("own-harness");
        std::fs::write(root.join("harness.json"), harness).expect("a harness file");
        for held in [0, 1] {
            let accounts =
                open_with_harness(&dirs, list.as_deref()).expect("the harness's own root opens");
            let registry = accounts.book.registry().expect("the registry");
            assert_eq!(registry.accounts.len(), held);
            let _added = accounts
                .book
                .add(
                    kyubi_matrix::storage::AcctId::new_random(),
                    "http://127.0.0.1:20123",
                    kyubi_matrix::storage::NetworkPolicy::Direct,
                    kyubi_core::settings::DEFAULT_PROFILE,
                )
                .expect("an account is recorded");
        }
        let _removed = std::fs::remove_dir_all(&root);
    }

    /// What the window asks after a start for a move of the keys (D634), and
    /// that a start goes on as any other where the keys are not where the
    /// move expects them.
    #[test]
    #[cfg(debug_assertions)]
    fn a_start_for_a_move_asks_for_it() {
        use kyubi_matrix::storage::{AcctId, FileStore};
        let (root, dirs) = scratch_root("ask-again");
        let ask = |again, secrets: &Secrets| {
            let (ask, note) = ask_again(again, secrets, RootSource::Flag, &dirs);
            assert_eq!(note, None);
            ask
        };
        let store: Arc<dyn SecretStore> = Arc::new(FileStore::at(&root.join("a-keyring")));
        let open = Secrets::Open(Arc::clone(&store), Vec::new());
        let behind = Secrets::Passphrase(PassphraseStart::AskExisting);
        assert!(matches!(
            ask(Again::Set, &open),
            Some(Ask::Start(PassphraseStart::AskNew))
        ));
        let book = AccountBook::open(store.as_ref(), &dirs.data).expect("accounts");
        let acct = AcctId::new_random();
        let direct = kyubi_matrix::storage::NetworkPolicy::Direct;
        let profile = kyubi_core::settings::DEFAULT_PROFILE;
        let _added = book
            .add(acct, "https://example.org", direct, profile)
            .expect("an account is recorded");
        let Some(Ask::Protect { accounts, .. }) = ask(Again::Set, &open) else {
            panic!("it asks to protect them");
        };
        assert_eq!(accounts, [acct]);
        assert!(matches!(ask(Again::Change, &behind), Some(Ask::Change)));
        for (again, secrets) in [
            (Again::Set, &behind),
            (Again::Change, &open),
            (Again::UseKeyring, &open),
            (Again::Locked, &open),
            (Again::Locked, &behind),
            (Again::LockedItself, &behind),
            (Again::StartedOver, &behind),
        ] {
            assert!(ask(again, secrets).is_none());
        }
        // A list that does not open is for the ordinary start to report.
        std::fs::write(dirs.data.join("accounts.enc"), b"damaged").expect("damaged");
        assert!(ask(Again::Set, &open).is_none());
        let _removed = std::fs::remove_dir_all(&root);
    }

    /// A command that reads beside a running kyubi leaves an old key file as
    /// it is (ST-30), whatever the keyring says; and once a passphrase has
    /// opened the keys, the start deletes it.
    #[test]
    fn a_reader_changes_nothing_and_a_start_forgets_the_old_file() {
        let (root, dirs) = scratch_root("old-key-file");
        std::fs::create_dir_all(&dirs.data).expect("the data directory");
        let old = dirs.data.join(key_move::OLD_KEYS_FILE);
        std::fs::write(&old, b"an earlier one").expect("written");
        std::fs::write(dirs.data.join("accounts.enc"), b"sealed").expect("a registry");
        let before = tree(&root);
        let _whatever = choose_secrets(
            BuildKind::Release,
            RootSource::Flag,
            &dirs,
            None,
            KeyStorage::Keyring,
            For::Reading,
        );
        assert_eq!(tree(&root), before);

        std::fs::remove_file(dirs.data.join("accounts.enc")).expect("no accounts");
        let store = PassphraseStore::create(&dirs.data, "seven paper cranes").expect("made");
        store
            .set(kyubi_matrix::storage::SecretName::StateKey, &[7; 32])
            .expect("stored");
        forget_copies(&Arc::new(store), RootSource::Flag, &dirs);
        assert!(!old.exists());
        let _removed = std::fs::remove_dir_all(&root);
    }

    /// A harness file that is there is never taken for none, which would
    /// open the root as the user's own; only a missing one is.
    #[test]
    #[cfg(debug_assertions)]
    fn a_damaged_harness_file_is_an_error() {
        let (root, _dirs) = scratch_root("damaged-harness");
        assert_eq!(read_harness(&root), Ok(None));
        let file = root.join("harness.json");
        for damaged in [
            "",
            "{ \"homeservers\": [\"http://127",
            "\u{feff}{ \"homeservers\": [] }",
            "{}",
            "{ \"homeservers\": \"http://127.0.0.1:1\" }",
            "{ \"homeservers\": [\"http://127.0.0.1:1\", 1] }",
        ] {
            std::fs::write(&file, damaged).expect("a harness file");
            assert!(read_harness(&root).is_err(), "{damaged}");
        }
        std::fs::write(&file, r#"{ "homeservers": [] }"#).expect("a harness file");
        assert_eq!(read_harness(&root), Ok(Some(Vec::new())));
        let _removed = std::fs::remove_dir_all(&root);
    }

    /// What the start asks before it opens the accounts: the gate refuses a
    /// root with no harness file or an empty list whatever accounts it holds.
    #[test]
    #[cfg(feature = "automation")]
    fn the_gate_refuses_a_root_that_is_no_harness_before_its_accounts_are_known() {
        let root = PathBuf::from("unused");
        let gate = |flag, harness: Option<&[String]>| {
            start_gate(
                BuildKind::Development,
                flag,
                RootSource::Flag,
                Some(&root),
                harness,
                &[],
            )
            .is_ok()
        };
        let list = ["http://127.0.0.1:20123".to_owned()];
        assert!(!gate(true, None));
        assert!(!gate(true, Some(&[])));
        assert!(gate(true, Some(&list)));
        assert!(gate(false, None), "a start without the endpoint");
    }

    /// Bug B64: the gate reads the allowlist as the network policy does, by
    /// scheme, host and port, so an account that could be added there does
    /// not lock the root at the next start.
    #[test]
    #[cfg(feature = "automation")]
    fn the_gate_admits_a_homeserver_however_it_was_typed() {
        let root = PathBuf::from("unused");
        let list = ["http://127.0.0.1:20123".to_owned()];
        let gate = |stored: &str| {
            start_gate(
                BuildKind::Development,
                true,
                RootSource::Flag,
                Some(&root),
                Some(&list),
                &[stored.to_owned()],
            )
            .is_ok()
        };
        for same in [
            "http://127.0.0.1:20123",
            "http://127.0.0.1:20123/",
            "HTTP://127.0.0.1:20123",
        ] {
            assert!(gate(same), "{same}");
        }
        for other in [
            "http://127.0.0.1:20124",
            "https://127.0.0.1:20123",
            "https://example.org",
            "no URL",
            "",
        ] {
            assert!(!gate(other), "{other}");
        }
    }

    /// The default of `advanced.logs.filter` is in the subset of `EnvFilter` syntax
    /// that tracing-subscriber's `Targets` reads.
    #[test]
    fn the_default_log_filter_parses() {
        let dir = std::env::temp_dir().join(format!("kyubi-filter-{}", std::process::id()));
        let settings = load_settings(&dir).expect("an empty config loads");
        let filter = resolved_log_filter(&settings).expect("it resolves");
        assert_eq!(filter, "warn,kyubi=info");
        let _parsed = tracing_subscriber::filter::Targets::from_str(&filter).expect("it parses");
    }

    /// D43: `network.connections.ipv4_only` resolves to `false` by default, and
    /// `--set` turns it on for the account manager.
    #[test]
    fn the_ipv4_only_setting_resolves() {
        let dir = std::env::temp_dir().join(format!("kyubi-ipv4-{}", std::process::id()));
        let mut settings = load_settings(&dir).expect("an empty config loads");
        assert_eq!(resolved_ipv4_only(&settings, &window_context()), Ok(false));
        apply_sets(&mut settings, &[(IPV4_ONLY.to_owned(), "true".to_owned())])
            .expect("the set applies");
        assert_eq!(resolved_ipv4_only(&settings, &window_context()), Ok(true));
    }

    /// D720: post-quantum key exchange comes first unless a profile or an
    /// account says otherwise, for the accounts that are restored and for a
    /// login into each profile alike.
    #[test]
    fn the_key_exchange_is_each_profiles_and_accounts_own() {
        use kyubi_settings::edit::EditOp;
        use kyubi_settings::write::{Edit, Target};

        let dir = std::env::temp_dir().join(format!("kyubi-key-exchange-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&dir);
        let mut settings = load_settings(&dir)
            .expect("an empty config loads")
            .with_memory_accounts();
        let ids = [(); 3].map(|()| kyubi_matrix::storage::AcctId::new_random().to_string());
        let [untouched, in_old, own] = &ids;
        let default = kyubi_core::settings::DEFAULT_PROFILE;
        for (acct, profile) in [(untouched, default), (in_old, "old"), (own, default)] {
            settings.set_account(
                acct,
                AccountInfo {
                    profile: profile.to_owned(),
                    network: kyubi_core::egress::NetworkPolicy::Direct,
                },
            );
        }
        for target in [
            Target::Profile("old".to_owned()),
            Target::Account(own.clone()),
        ] {
            settings
                .write(&Edit {
                    target,
                    condition: None,
                    key: KEY_EXCHANGE.to_owned(),
                    op: EditOp::Set("classical".into()),
                })
                .expect("the layer is written");
        }

        let inputs = restore_inputs(&settings, &ids).expect("the accounts restore");
        for (acct, expected) in [
            (untouched, KeyExchange::PostQuantum),
            (in_old, KeyExchange::Classical),
            (own, KeyExchange::Classical),
        ] {
            let id = kyubi_matrix::storage::AcctId::parse(acct).expect("an acct-id");
            let account = inputs.accounts.get(&id).expect("the account's settings");
            assert_eq!(account.key_exchange, expected);
        }
        let logins = profile_settings(&settings)
            .expect("the profiles resolve")
            .into_iter()
            .map(|(name, own)| (name, own.key_exchange))
            .collect::<Vec<_>>();
        assert_eq!(
            logins,
            [
                (default.to_owned(), KeyExchange::PostQuantum),
                ("old".to_owned(), KeyExchange::Classical),
            ]
        );
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// NP-4: `network.tor.required` resolves to what the settings file says,
    /// `false` with none, and `--set` turns it on for the account manager.
    #[test]
    fn the_require_tor_setting_resolves() {
        let dir = std::env::temp_dir().join(format!("kyubi-require-tor-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&dir);
        let mut settings = load_settings(&dir).expect("an empty config loads");
        assert_eq!(
            resolved_require_tor(&settings, &window_context()),
            Ok(false)
        );
        apply_sets(
            &mut settings,
            &[(REQUIRE_TOR.to_owned(), "true".to_owned())],
        )
        .expect("the set applies");
        assert_eq!(resolved_require_tor(&settings, &window_context()), Ok(true));

        std::fs::create_dir_all(&dir).expect("a directory");
        std::fs::write(
            dir.join("settings.toml"),
            "[network.tor]\nrequired = true\n",
        )
        .expect("a settings file");
        let settings = load_settings(&dir).expect("the config loads");
        assert_eq!(resolved_require_tor(&settings, &window_context()), Ok(true));
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// D145: a profile that requires Tor requires it of its own accounts
    /// alone, whichever profile is the default, and an account's own
    /// `network.connections.ipv4_only` is its own; both reach the restore and
    /// what a login into each profile takes. The application's requirement
    /// binds every profile, which cannot take it back.
    #[test]
    fn each_profile_and_account_has_its_own_network_settings() {
        use kyubi_settings::edit::EditOp;
        use kyubi_settings::write::{Edit, Target};

        let dir = std::env::temp_dir().join(format!("kyubi-own-network-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&dir);
        let mut settings = load_settings(&dir)
            .expect("an empty config loads")
            .with_memory_accounts();
        let strict = kyubi_matrix::storage::AcctId::new_random().to_string();
        let plain = kyubi_matrix::storage::AcctId::new_random().to_string();
        let default = kyubi_core::settings::DEFAULT_PROFILE;
        for (acct, profile) in [(&strict, "strict"), (&plain, default)] {
            settings.set_account(
                acct,
                AccountInfo {
                    profile: profile.to_owned(),
                    network: kyubi_core::egress::NetworkPolicy::Direct,
                },
            );
        }
        let set = |target: Target, key: &str, value: bool| Edit {
            target,
            condition: None,
            key: key.to_owned(),
            op: EditOp::Set(serde_json::Value::Bool(value)),
        };
        settings
            .write(&set(
                Target::Profile("strict".to_owned()),
                REQUIRE_TOR,
                true,
            ))
            .expect("a profile may require Tor");
        settings
            .write(&set(Target::Account(plain.clone()), IPV4_ONLY, true))
            .expect("an account may keep to IPv4");

        let accounts = [strict.clone(), plain.clone()];
        // `require_tor` and `ipv4_only`.
        let restored = |settings: &Settings, acct: &str| {
            let id = kyubi_matrix::storage::AcctId::parse(acct).expect("an acct-id");
            let inputs = restore_inputs(settings, &accounts).expect("the accounts restore");
            let own = inputs.accounts.get(&id).expect("the account's settings");
            (own.require_tor, own.ipv4_only)
        };
        assert_eq!(restored(&settings, &strict), (true, false));
        assert_eq!(restored(&settings, &plain), (false, true));
        let logins = profile_settings(&settings)
            .expect("the profiles resolve")
            .into_iter()
            .map(|(name, own)| (name, own.require_tor, own.ipv4_only))
            .collect::<Vec<_>>();
        assert_eq!(
            logins,
            [
                (default.to_owned(), false, false),
                ("strict".to_owned(), true, false),
            ],
            "the default profile and the accounts' own"
        );

        settings
            .write(&set(Target::Application, REQUIRE_TOR, true))
            .expect("the application may require Tor");
        settings
            .write(&set(
                Target::Profile(default.to_owned()),
                REQUIRE_TOR,
                false,
            ))
            .expect("the layer is written");
        assert_eq!(
            restored(&settings, &plain),
            (true, true),
            "a profile cannot take the application's requirement back"
        );
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// A settings file that cannot be read may have required Tor, so the
    /// account manager is told that it does (D147): a profile's file for the
    /// profile's accounts and logins, the application's for every account.
    #[test]
    fn a_settings_file_that_cannot_be_read_requires_tor() {
        let dir = std::env::temp_dir().join(format!("kyubi-unread-tor-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&dir);
        let strict = kyubi_matrix::storage::AcctId::new_random();
        let plain = kyubi_matrix::storage::AcctId::new_random();
        let default = kyubi_core::settings::DEFAULT_PROFILE;
        let accounts = [strict.to_string(), plain.to_string()];
        // Whether each account, then each profile's logins, require Tor.
        let required = || {
            let mut settings = load_settings(&dir).expect("the config loads");
            for (acct, profile) in accounts.iter().zip(["strict", default]) {
                settings.set_account(
                    acct,
                    AccountInfo {
                        profile: profile.to_owned(),
                        network: kyubi_core::egress::NetworkPolicy::Direct,
                    },
                );
            }
            let inputs = restore_inputs(&settings, &accounts).expect("the accounts restore");
            let own = |id| {
                inputs
                    .accounts
                    .get(id)
                    .expect("the account's settings")
                    .require_tor
            };
            let logins = profile_settings(&settings)
                .expect("the profiles resolve")
                .values()
                .map(|own| own.require_tor)
                .collect::<Vec<_>>();
            (own(&strict), own(&plain), logins)
        };
        let file = dir.join("profiles").join("strict").join("settings.jsonc");
        std::fs::create_dir_all(file.parent().expect("a directory")).expect("a directory");
        std::fs::write(&file, "{ \"network.tor.required\": true").expect("a settings file");
        // The default profile comes first.
        assert_eq!(required(), (true, false, vec![false, true]));
        std::fs::write(&file, "{}").expect("a settings file");
        assert_eq!(required(), (false, false, vec![false, false]));
        std::fs::write(dir.join("settings.jsonc"), "{").expect("a settings file");
        assert_eq!(required(), (true, true, vec![true, true]));
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// On Tails the derived policy value reaches the account manager,
    /// whatever the settings file says.
    #[test]
    fn tails_requires_tor_of_the_account_manager() {
        let dir = std::env::temp_dir().join(format!("kyubi-tails-tor-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a directory");
        std::fs::write(
            dir.join("settings.toml"),
            "[network.tor]\nrequired = false\n",
        )
        .expect("a settings file");
        let settings = Settings::load(kyubi_settings::store::Options {
            config: dir.clone(),
            machine_policy: None,
            env: kyubi_core::network::EnvFindings {
                whonix_workstation_file: false,
                whonix_marker_file: false,
                tails_version_file: true,
                tor_socks_vars: false,
            },
            new_file_format: kyubi_settings::schema::FileFormat::Jsonc,
        })
        .expect("the config loads")
        .with_memory_accounts();
        assert_eq!(resolved_require_tor(&settings, &window_context()), Ok(true));
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// NP-9: `network.tor.detect_environment` resolves to `true` by default,
    /// and `--set` turns it off for the account manager.
    #[test]
    fn the_detect_environment_setting_resolves() {
        let dir = std::env::temp_dir().join(format!("kyubi-detect-{}", std::process::id()));
        let mut settings = load_settings(&dir).expect("an empty config loads");
        assert_eq!(resolved_detect_environment(&settings), Ok(true));
        apply_sets(
            &mut settings,
            &[(DETECT_ENVIRONMENT.to_owned(), "false".to_owned())],
        )
        .expect("the set applies");
        assert_eq!(resolved_detect_environment(&settings), Ok(false));
    }

    /// `security.encryption.backup_download` resolves to `once` by default, and `--set`
    /// chooses the per-message download for the account manager.
    #[test]
    fn the_backup_download_setting_resolves() {
        let dir = std::env::temp_dir().join(format!("kyubi-backup-{}", std::process::id()));
        let mut settings = load_settings(&dir).expect("an empty config loads");
        assert_eq!(
            resolved_backup_download(&settings, &window_context()),
            Ok(BackupDownload::Once)
        );
        apply_sets(
            &mut settings,
            &[(
                BACKUP_DOWNLOAD.to_owned(),
                "once-and-per-message".to_owned(),
            )],
        )
        .expect("the set applies");
        assert_eq!(
            resolved_backup_download(&settings, &window_context()),
            Ok(BackupDownload::OnceAndPerMessage)
        );
    }

    /// `security.encryption.receive_from` (TODO.md, "`security.encryption.receive_from` as a
    /// registered setting"): the restore resolves it in each account's own
    /// context, so an account whose layer says `cross-signed` is built
    /// `cross-signed` while another account and the window, which a new
    /// login takes, keep `any-device` (D135). `security.encryption.send_to` resolves
    /// the same way, and keeps `cross-signed-devices` by default.
    #[test]
    fn the_restore_resolves_receive_from_in_each_accounts_own_context() {
        use kyubi_settings::edit::EditOp;
        use kyubi_settings::write::{Edit, Target};

        let dir = std::env::temp_dir().join(format!("kyubi-receive-from-{}", std::process::id()));
        let mut settings = load_settings(&dir)
            .expect("an empty config loads")
            .with_memory_accounts();
        let strict = kyubi_matrix::storage::AcctId::new_random().to_string();
        let other = kyubi_matrix::storage::AcctId::new_random().to_string();
        for acct in [&strict, &other] {
            settings.set_account(
                acct,
                AccountInfo {
                    profile: kyubi_core::settings::DEFAULT_PROFILE.to_owned(),
                    network: kyubi_core::egress::NetworkPolicy::Direct,
                },
            );
        }
        settings
            .write(&Edit {
                target: Target::Account(strict.clone()),
                condition: None,
                key: RECEIVE_FROM.to_owned(),
                op: EditOp::Set(serde_json::Value::from("cross-signed")),
            })
            .expect("the layer is written");

        assert_eq!(
            resolved_receive_from(&settings, &window_context()),
            Ok(ReceiveFrom::AnyDevice),
            "the window's value, which a new login takes"
        );
        assert_eq!(
            resolved_send_to(&settings, &window_context()),
            Ok(SendTo::CrossSignedDevices)
        );
        let inputs = restore_inputs(&settings, &[strict.clone(), other.clone()])
            .expect("the accounts restore");
        let receive_from = |acct: &str| {
            let id = kyubi_matrix::storage::AcctId::parse(acct).expect("an acct-id");
            inputs.accounts.get(&id).map(|s| s.receive_from)
        };
        assert_eq!(receive_from(&strict), Some(ReceiveFrom::CrossSigned));
        assert_eq!(receive_from(&other), Some(ReceiveFrom::AnyDevice));
        let send_to = |acct: &str| {
            let id = kyubi_matrix::storage::AcctId::parse(acct).expect("an acct-id");
            inputs.accounts.get(&id).map(|s| s.send_to)
        };
        assert_eq!(send_to(&other), Some(SendTo::CrossSignedDevices));
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// D595: how each account starts goes to the account manager with the
    /// rest, and one whose setting cannot be read is told as such.
    #[test]
    fn the_start_modes_reach_the_restore() {
        use kyubi_core::connect_when::StartMode;
        let cases = [
            ("{}", StartMode::Auto),
            (
                r#"{ "accounts.connection.start_mode": "auto" }"#,
                StartMode::Auto,
            ),
            (
                r#"{ "accounts.connection.start_mode": "paused" }"#,
                StartMode::Paused,
            ),
            (
                r#"{ "accounts.connection.start_mode": "on-demand" }"#,
                StartMode::OnDemand,
            ),
            (
                r#"{ "accounts.connection.start_mode": 7 }"#,
                StartMode::Unread,
            ),
            ("{", StartMode::Unread),
        ];
        let dir = std::env::temp_dir().join(format!("kyubi-modes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a directory");
        for (text, mode) in cases {
            std::fs::write(dir.join("settings.jsonc"), text).expect("a settings file");
            let mut settings = load_settings(&dir)
                .expect("the settings load")
                .with_memory_accounts();
            let id = kyubi_matrix::storage::AcctId::new_random();
            let acct = id.to_string();
            settings.set_account(
                &acct,
                AccountInfo {
                    profile: kyubi_core::settings::DEFAULT_PROFILE.to_owned(),
                    network: kyubi_core::egress::NetworkPolicy::Direct,
                },
            );
            let inputs = restore_inputs(&settings, &[acct]).expect("the account restores");
            assert_eq!(inputs.modes, Some(HashMap::from([(id, mode)])), "{text}");
        }
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// D11: `privacy.timing.startup_delay_max_secs` resolves to 30 by
    /// default, and `--set` changes the bound the restore is given.
    #[test]
    fn the_startup_delay_setting_resolves() {
        let dir = std::env::temp_dir().join(format!("kyubi-delay-{}", std::process::id()));
        let mut settings = load_settings(&dir).expect("an empty config loads");
        assert_eq!(resolved_startup_delay(&settings), Ok(30));
        apply_sets(
            &mut settings,
            &[(STARTUP_DELAY_MAX.to_owned(), "0".to_owned())],
        )
        .expect("the set applies");
        assert_eq!(resolved_startup_delay(&settings), Ok(0));
        let inputs = restore_inputs(&settings, &[]).expect("no accounts restore");
        assert_eq!(inputs.max_secs, 0);
        assert!(inputs.accounts.is_empty());
    }

    /// `network.tor.bridges` is empty by default, and what is set reaches
    /// the helper's configuration.
    #[test]
    fn the_bridges_setting_resolves() {
        let dir = std::env::temp_dir().join(format!("kyubi-bridges-{}", std::process::id()));
        let mut settings = load_settings(&dir).expect("an empty config loads");
        assert_eq!(resolved_bridges(&settings), Ok(Vec::new()));
        // An address of the documentation range (RFC 5737).
        let bridge = "192.0.2.7:443 0123456789ABCDEF0123456789ABCDEF01234567";
        std::fs::create_dir_all(&dir).expect("the directory");
        std::fs::write(
            dir.join("settings.jsonc"),
            format!("{{\"network.tor.bridges\": [\"{bridge}\"]}}"),
        )
        .expect("the file is written");
        settings = load_settings(&dir).expect("the config loads");
        assert_eq!(resolved_bridges(&settings), Ok(vec![bridge.to_owned()]));
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// The restore resolves `messages.threads.subscriptions` in each account's own
    /// context (TODO.md, threads at restore): one account's layer turns
    /// subscriptions on where its profile has them off, and another account
    /// and the window's context, which a new login takes, keep the profile's
    /// value.
    #[cfg(feature = "feature-threads")]
    #[test]
    fn the_restore_resolves_threading_in_each_accounts_own_context() {
        use kyubi_settings::edit::EditOp;
        use kyubi_settings::write::{Edit, Target};

        let set = |target: Target, key: &str, value: bool| Edit {
            target,
            condition: None,
            key: key.to_owned(),
            op: EditOp::Set(serde_json::Value::Bool(value)),
        };
        let dir = std::env::temp_dir().join(format!("kyubi-threading-{}", std::process::id()));
        let mut settings = load_settings(&dir)
            .expect("an empty config loads")
            .with_memory_accounts();
        let subscribed = kyubi_matrix::storage::AcctId::new_random().to_string();
        let other = kyubi_matrix::storage::AcctId::new_random().to_string();
        for acct in [&subscribed, &other] {
            settings.set_account(
                acct,
                AccountInfo {
                    profile: kyubi_core::settings::DEFAULT_PROFILE.to_owned(),
                    network: kyubi_core::egress::NetworkPolicy::Direct,
                },
            );
        }
        let profile = || Target::Profile(kyubi_core::settings::DEFAULT_PROFILE.to_owned());
        for edit in [
            set(profile(), THREADS_SUBSCRIPTIONS, false),
            set(
                Target::Account(subscribed.clone()),
                THREADS_SUBSCRIPTIONS,
                true,
            ),
        ] {
            settings.write(&edit).expect("the layer is written");
        }

        assert_eq!(
            resolved_threading(&settings, &window_context()),
            Threading::On {
                subscriptions: false
            },
            "the profile's value"
        );
        let inputs = restore_inputs(&settings, &[subscribed.clone(), other.clone()])
            .expect("the accounts restore");
        let threading = |acct: &str| {
            let id = kyubi_matrix::storage::AcctId::parse(acct).expect("an acct-id");
            inputs.accounts.get(&id).map(|s| s.threading)
        };
        assert_eq!(
            threading(&subscribed),
            Some(Threading::On {
                subscriptions: true
            }),
            "the account's own subscriptions"
        );
        assert_eq!(
            threading(&other),
            Some(Threading::On {
                subscriptions: false
            }),
            "the profile's value"
        );
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// `config` takes `--data-root` before or after its subcommand.
    #[test]
    fn config_subcommands_parse() {
        let Ok(Run::Config { data_root, command }) =
            parse(&["--data-root", "r", "config", "check", "--format", "json"])
        else {
            panic!("config check parses");
        };
        assert_eq!(data_root, Some(PathBuf::from("r")));
        assert_eq!(
            command,
            config::Command::Check {
                json: true,
                scope: None
            }
        );
        let Ok(Run::Config { data_root, command }) = parse(&[
            "config",
            "get",
            "advanced.logs.filter",
            "--explain",
            "--data-root",
            "s",
        ]) else {
            panic!("config get parses");
        };
        assert_eq!(data_root, Some(PathBuf::from("s")));
        assert_eq!(
            command,
            config::Command::Get {
                key: "advanced.logs.filter".to_owned(),
                explain: true,
                profile: "default".to_owned()
            }
        );
        let _refused = parse(&["config"]).unwrap_err();
        let _refused = parse(&["config", "check", "--scope", "room"]).unwrap_err();
        let _refused = parse(&["--automation", "config", "check"]).unwrap_err();
    }
}
