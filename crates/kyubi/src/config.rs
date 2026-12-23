// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi config`: the settings files read through `kyubi-settings`, without
//! the GUI, accounts or network
//! ([configuration.md, Where diagnostics appear](../../../docs/configuration.md#where-diagnostics-appear)).
//!
//! - `check [--format text|json] [--scope <scope>]` prints every scope
//!   file's diagnostics and exits 1 when any is an error.
//! - `path` prints where each scope file is, or would be created.
//! - `defaults` prints every setting's default as one JSON object.
//! - `schema` writes the four scope schemas into `<config>/schemas/`,
//!   rewriting only those that changed.
//! - `get <key> [--explain] [--profile <name>]` prints a setting's value for
//!   a window of the profile, and with `--explain` every layer that set it.
//!
//! An account's own settings, and those of its rooms, are sealed (D620,
//! D146) and need its keys, so none of these reads them.
//!
//! Each takes `--data-root <dir>` like the app, so the configuration
//! directory is the one `kyubi_core::dirs::choose_root` picks. A usage
//! error or a store that does not load exits 2, as a refused start does.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use kyubi_settings::check::{self, ScopeFilter};
use kyubi_settings::store::{Context, FileId, Settings};
use serde_json::{Value, json};

use crate::{build_kind, choose_dirs, load_settings, refuse};

/// One `kyubi config` subcommand.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Command {
    /// `check`: diagnostics, as text lines or JSON.
    Check {
        /// `--format json`.
        json: bool,
        /// `--scope <scope>`.
        scope: Option<ScopeFilter>,
    },
    /// `path`: each scope file's path.
    Path,
    /// `defaults`: every default, as JSON.
    Defaults,
    /// `schema`: write the scope schemas.
    Schema,
    /// `get <key>`: a setting's value for a window of `profile`.
    Get {
        /// The setting.
        key: String,
        /// `--explain`: every layer that set it, and what it did.
        explain: bool,
        /// `--profile <name>`, `default` when absent.
        profile: String,
    },
}

const USAGE: &str = "config takes check [--format text|json] [--scope <scope>], path, \
     defaults, schema, or get <key> [--explain] [--profile <name>]";

/// Parses what follows `config`. `--data-root` may come before or after the
/// subcommand.
pub(crate) fn parse(
    it: &mut impl Iterator<Item = OsString>,
    mut data_root: Option<PathBuf>,
) -> Result<(Option<PathBuf>, Command), String> {
    let sub = it.next().ok_or(USAGE)?;
    let mut json = false;
    let mut scope = None;
    let mut explain = false;
    let mut profile = None;
    let mut key = None;
    while let Some(arg) = it.next() {
        let word = arg.to_str().ok_or(USAGE)?;
        let mut value = |what: &str| {
            it.next()
                .and_then(|v| v.to_str().map(str::to_owned))
                .ok_or_else(|| format!("{what} needs a value"))
        };
        match (sub.to_str(), word) {
            (_, "--data-root") => {
                data_root = Some(PathBuf::from(value("--data-root")?));
            }
            (Some("check"), "--format") => {
                json = match value("--format")?.as_str() {
                    "json" => true,
                    "text" => false,
                    _ => return Err("--format takes text or json".to_owned()),
                };
            }
            (Some("check"), "--scope") => {
                let word = value("--scope")?;
                scope = Some(
                    ScopeFilter::parse(&word)
                        .ok_or("--scope takes application, profile or policy")?,
                );
            }
            (Some("get"), "--explain") => explain = true,
            (Some("get"), "--profile") => profile = Some(value("--profile")?),
            (Some("get"), _) if key.is_none() && !word.starts_with("--") => {
                key = Some(word.to_owned());
            }
            _ => return Err(USAGE.to_owned()),
        }
    }
    let command = match sub.to_str() {
        Some("check") => Command::Check { json, scope },
        Some("path") => Command::Path,
        Some("defaults") => Command::Defaults,
        Some("schema") => Command::Schema,
        Some("get") => Command::Get {
            key: key.ok_or("config get needs a setting's key")?,
            explain,
            profile: profile.unwrap_or_else(|| kyubi_core::settings::DEFAULT_PROFILE.to_owned()),
        },
        _ => return Err(USAGE.to_owned()),
    };
    Ok((data_root, command))
}

/// Prints `text` on stdout.
fn print(text: &str) {
    #[expect(
        clippy::print_stdout,
        reason = "`kyubi config` prints its answer on stdout, as configuration.md designs it"
    )]
    {
        print!("{text}");
    }
}

/// Runs one subcommand.
pub(crate) fn run(data_root: Option<PathBuf>, command: Command) -> ExitCode {
    let config = match choose_dirs(build_kind(), data_root) {
        Ok((_, dirs)) => dirs.config,
        Err(reason) => return refuse(&reason),
    };
    if command == Command::Schema {
        let registry = match kyubi_settings::Registry::collect() {
            Ok(registry) => registry,
            Err(e) => return refuse(&format!("the setting registry is inconsistent: {e}")),
        };
        return match kyubi_settings::schema::write_schemas(&registry, &config) {
            Ok(written) => {
                for (file, changed) in written {
                    let what = if changed { "written" } else { "unchanged" };
                    print(&format!("schemas/{}: {what}\n", file.file_name()));
                }
                ExitCode::SUCCESS
            }
            Err(e) => refuse(&e.to_string()),
        };
    }
    let settings = match load_settings(&config) {
        Ok(settings) => settings,
        Err(reason) => return refuse(&reason),
    };
    match command {
        Command::Check { json, scope } => {
            let report = check::report(&settings, scope);
            if json {
                print(&format!("{}\n", report.json()));
            } else {
                print(&report.text());
            }
            if report.has_errors() {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Command::Path => {
            print(&paths(&settings));
            ExitCode::SUCCESS
        }
        Command::Defaults => match settings.registry().defaults() {
            Ok(defaults) => {
                let object: serde_json::Map<String, Value> = defaults
                    .into_iter()
                    .map(|(k, v)| (k.to_owned(), v))
                    .collect();
                let text = serde_json::to_string_pretty(&Value::Object(object))
                    .unwrap_or_else(|_| "{}".to_owned());
                print(&format!("{text}\n"));
                ExitCode::SUCCESS
            }
            Err(_) => refuse("a setting's default does not serialize"),
        },
        Command::Get {
            key,
            explain,
            profile,
        } => match get(&settings, &key, explain, &profile) {
            Ok(value) => {
                print(&format!("{value}\n"));
                ExitCode::SUCCESS
            }
            Err(reason) => refuse(&reason),
        },
        Command::Schema => ExitCode::SUCCESS,
    }
}

/// One line per scope file: its scope, then its path, or the directory a
/// new one would be created in.
fn paths(settings: &Settings) -> String {
    let mut lines = vec![format!("config: {}", settings.config_dir().display())];
    for file in settings.files() {
        let name = match &file.id {
            FileId::Application => "application".to_owned(),
            FileId::Profile(name) => format!("profile {name}"),
            // Sealed, so never read here.
            FileId::Account(_) | FileId::Rooms(_) => continue,
            FileId::UserPolicy => "policy".to_owned(),
            FileId::MachinePolicy => "machine policy".to_owned(),
        };
        let place = match (&file.path, settings.directory(&file.id)) {
            (Some(path), _) => path.display().to_string(),
            (None, Some(dir)) => format!("none yet, in {}", dir.display()),
            (None, None) => "none".to_owned(),
        };
        lines.push(format!("{name}: {place}"));
    }
    lines.push(String::new());
    lines.join("\n")
}

/// `get`: the value for a window of `profile`, and with `explain` each
/// layer's origin, role, trust and value.
fn get(settings: &Settings, key: &str, explain: bool, profile: &str) -> Result<Value, String> {
    let stack = settings
        .stack(&Context::Window { profile })
        .map_err(|e| e.to_string())?;
    if !explain {
        let resolved = stack.get(key).map_err(|e| format!("{key}: {e}"))?;
        return Ok(json!({ "key": key, "value": resolved.value, "managed": resolved.locked }));
    }
    let inspection = stack.inspect(key).map_err(|e| format!("{key}: {e}"))?;
    Ok(json!({
        "key": key,
        "value": inspection.value,
        "managed": inspection.locked,
        "default": inspection.default,
        "layers": inspection.layers.iter().map(|l| json!({
            "origin": l.origin.name(),
            "conditions": l.conditions,
            "trusted": l.trusted,
            "role": l.role.name(),
            "value": l.value,
            "unread": l.unread,
        })).collect::<Vec<_>>(),
    }))
}
