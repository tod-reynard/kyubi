// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi config`: the settings files read through `kyubi-settings`, without
//! the GUI, accounts or network
//! ([configuration.md, Where diagnostics appear](../../../docs/configuration.md#where-diagnostics-appear)).
//!
//! - `check [--format text|json] [--scope <scope>]` prints the diagnostics
//!   of every scope file and of the keymap file, and exits 1 when any is an
//!   error.
//! - `path` prints where each scope file and the keymap file is, or would be
//!   created.
//! - `defaults [--format toml|jsonc|yaml|json]` prints every setting's
//!   default as a settings file, TOML unless told otherwise, or as one JSON
//!   object.
//! - `schema` writes the four scope schemas and the keymap file's into
//!   `<config>/schemas/`, rewriting only those that changed, as every start
//!   of the app does.
//! - `convert <application|profile|policy|keymap> --to toml|jsonc|yaml
//!   [--profile <name>]` writes a file again in another format, its comments
//!   included, and puts the old one aside.
//! - `get <key> [--explain] [--profile <name>]` prints a setting's value for
//!   a window of the profile, and with `--explain` every layer that set it.
//!
//! An account's own settings, and those of its rooms, are sealed (D620,
//! D146) and need its keys, so none of these reads them. One more does, with
//! the keys:
//!
//! - `edit [--room | --space]` opens the settings of an account, or of a
//!   room or a space of it, in the user's text editor (`edit_text.rs`).
//!
//! Each takes `--data-root <dir>` like the app, so the configuration
//! directory is the one `kyubi_core::dirs::choose_root` picks. A usage
//! error or a store that does not load exits 2, as a refused start does.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use std::path::Path;

use kyubi_settings::check::{self, FileReport, ScopeFilter};
use kyubi_settings::reformat::{Reformatted, defaults_text, reformat_keymap};
use kyubi_settings::schema::{FileFormat, WriteSchemasError};
use kyubi_settings::store::{Context, FileId, Settings};
use kyubi_ui::keymap;
use serde_json::{Value, json};

use crate::authenticate::KeySource;
use crate::edit_text::Which;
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
    /// `defaults`: every default, as a settings file of a format, or as one
    /// JSON object.
    Defaults(Option<FileFormat>),
    /// `convert <file> --to <format>`: a file in another format.
    Convert {
        /// Which file.
        file: Convertible,
        /// `--to <format>`.
        to: FileFormat,
    },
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
    /// `edit`: sealed settings in the user's text editor.
    Edit(Which, KeySource),
}

/// A file `convert` writes in another format.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Convertible {
    /// A settings file.
    Settings(FileId),
    /// The keymap file.
    Keymap,
}

const USAGE: &str = "config takes check [--format text|json] [--scope <scope>], path, \
     defaults [--format toml|jsonc|yaml|json], schema, \
     convert <application|profile|policy|keymap> --to toml|jsonc|yaml [--profile <name>], \
     get <key> [--explain] [--profile <name>], or edit [--room | --space] \
     [--key-file <path>] [--passphrase-fd <n>]";

/// The format a word names.
fn format(word: &str) -> Option<FileFormat> {
    match word {
        "toml" => Some(FileFormat::Toml),
        "jsonc" => Some(FileFormat::Jsonc),
        "yaml" => Some(FileFormat::Yaml),
        _ => None,
    }
}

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
    let mut defaults = Some(FileFormat::Toml);
    let mut to = None;
    let mut which = Which::Account;
    let mut from = KeySource::default();
    while let Some(arg) = it.next() {
        let word = arg.to_str().ok_or(USAGE)?;
        if sub == "edit" && from.take(word, it)? {
            continue;
        }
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
                        .ok_or("--scope takes application, profile, policy or keymap")?,
                );
            }
            (Some("defaults"), "--format") => {
                defaults = match value("--format")?.as_str() {
                    "json" => None,
                    word => Some(format(word).ok_or("--format takes toml, jsonc, yaml or json")?),
                };
            }
            (Some("convert"), "--to") => {
                to = Some(format(&value("--to")?).ok_or("--to takes toml, jsonc or yaml")?);
            }
            (Some("edit"), "--room") if which == Which::Account => which = Which::Room,
            (Some("edit"), "--space") if which == Which::Account => which = Which::Space,
            (Some("get"), "--explain") => explain = true,
            (Some("get" | "convert"), "--profile") => profile = Some(value("--profile")?),
            (Some("get" | "convert"), _) if key.is_none() && !word.starts_with("--") => {
                key = Some(word.to_owned());
            }
            _ => return Err(USAGE.to_owned()),
        }
    }
    let command = match sub.to_str() {
        Some("check") => Command::Check { json, scope },
        Some("path") => Command::Path,
        Some("defaults") => Command::Defaults(defaults),
        Some("convert") => {
            let to = to.ok_or("config convert needs --to toml, jsonc or yaml")?;
            let named = profile.is_some();
            let file = match key.as_deref() {
                Some("profile") => Convertible::Settings(FileId::Profile(
                    profile.unwrap_or_else(|| kyubi_core::settings::DEFAULT_PROFILE.to_owned()),
                )),
                _ if named => return Err("--profile goes with convert profile".to_owned()),
                Some("application") => Convertible::Settings(FileId::Application),
                Some("policy") => Convertible::Settings(FileId::UserPolicy),
                Some("keymap") => Convertible::Keymap,
                _ => {
                    return Err(
                        "config convert takes application, profile, policy or keymap".to_owned(),
                    );
                }
            };
            Command::Convert { file, to }
        }
        Some("schema") => Command::Schema,
        Some("edit") if from.takes_standard_input() => {
            return Err(
                "config edit asks its questions on standard input, so --passphrase-fd cannot be 0"
                    .to_owned(),
            );
        }
        Some("edit") => Command::Edit(which, from),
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
    if let Command::Edit(which, from) = &command {
        return crate::edit_text::run(data_root, *which, from);
    }
    let config = match choose_dirs(build_kind(), data_root) {
        Ok((_, dirs)) => dirs.config,
        Err(reason) => return refuse(&reason),
    };
    if command == Command::Schema {
        return match write_schemas(&config) {
            Ok(written) => {
                for (name, changed) in written {
                    let what = if changed { "written" } else { "unchanged" };
                    print(&format!("schemas/{name}: {what}\n"));
                }
                ExitCode::SUCCESS
            }
            Err(failed) => refuse(&failed.said),
        };
    }
    let mut settings = match load_settings(&config) {
        Ok(settings) => settings,
        Err(reason) => return refuse(&reason),
    };
    match command {
        Command::Check { json, scope } => {
            let mut report = check::report(&settings, scope);
            if scope.is_none_or(|scope| scope == ScopeFilter::Keymap) {
                match keymap_report(&config) {
                    Ok(keymap) => report.files.extend(keymap),
                    Err(reason) => return refuse(&reason),
                }
            }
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
        Command::Convert { file, to } => {
            let done = match file {
                Convertible::Settings(id) => settings.reformat(&id, to),
                Convertible::Keymap => reformat_keymap(&config, to),
            };
            match done {
                Ok(Reformatted { path, aside }) => {
                    print(&format!("written: {}\n", path.display()));
                    print(&format!("the old file is now: {}\n", aside.display()));
                    ExitCode::SUCCESS
                }
                Err(e) => refuse(&e.to_string()),
            }
        }
        Command::Defaults(Some(format)) => match defaults_text(settings.registry(), format) {
            Ok(text) => {
                print(&text);
                ExitCode::SUCCESS
            }
            Err(_) => refuse("a setting's default does not serialize"),
        },
        Command::Defaults(None) => match settings.registry().defaults() {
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
        Command::Schema | Command::Edit(..) => ExitCode::SUCCESS,
    }
}

/// Why the schemas were not written.
pub(crate) struct SchemasNotWritten {
    /// For whoever ran the command.
    said: String,
    /// For the log, by a word.
    pub(crate) why: &'static str,
}

/// Writes every schema a text editor reads beside kyubi's files, and says of
/// each whether it had changed: the scopes' and the keymap file's.
pub(crate) fn write_schemas(config: &Path) -> Result<Vec<(String, bool)>, SchemasNotWritten> {
    let registry = kyubi_settings::Registry::collect().map_err(|e| SchemasNotWritten {
        said: format!("the setting registry is inconsistent: {e}"),
        why: "registry",
    })?;
    let said = |e: WriteSchemasError| SchemasNotWritten {
        said: e.to_string(),
        why: match &e {
            WriteSchemasError::Generate(_) => "not_generated",
            WriteSchemasError::Io { source, .. } => kyubi_net::failure::io_word(source),
        },
    };
    let scopes = kyubi_settings::schema::write_schemas(&registry, config).map_err(said)?;
    let mut written: Vec<_> = scopes
        .into_iter()
        .map(|(file, changed)| (AsRef::<str>::as_ref(&file).to_owned(), changed))
        .collect();
    let keymap = keymap::schema::write(config).map_err(said)?;
    written.push((kyubi_settings::keymap::SCHEMA_FILE.to_owned(), keymap));
    Ok(written)
}

/// The keymap file's problems, for `check`, if it has some.
fn keymap_report(config: &Path) -> Result<Option<FileReport>, String> {
    let file = kyubi_settings::keymap::load(config).map_err(|e| e.to_string())?;
    let system = kyubi_settings::convert::host_system();
    let diagnostics = keymap::user::check(&file, system).diagnostics;
    let name = file.path.as_deref().and_then(Path::file_name);
    let name = name.map_or_else(
        || kyubi_settings::keymap::STEM.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    Ok((!diagnostics.is_empty()).then_some(FileReport { name, diagnostics }))
}

/// One line per file: its scope, then its path, or the directory a new one
/// would be created in. The keymap file comes last.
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
    let keymap = kyubi_settings::keymap::load(settings.config_dir());
    let place = match keymap.ok().and_then(|file| file.path) {
        Some(path) => path.display().to_string(),
        None => format!("none yet, in {}", settings.config_dir().display()),
    };
    lines.push(format!("keymap: {place}"));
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

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(words: &[&str]) -> Result<Command, String> {
        parse(&mut words.iter().map(OsString::from), None).map(|(_, command)| command)
    }

    /// `edit` takes the options of `kyubi logs` for the keys (D623), and no
    /// other subcommand does.
    #[test]
    fn edit_takes_what_opens_the_keys() {
        let mut from = KeySource::default();
        for option in ["--passphrase-fd", "--key-file"] {
            let taken = from.take(option, &mut std::iter::once(OsString::from("3")));
            assert_eq!(taken, Ok(true));
        }
        let words = ["edit", "--passphrase-fd", "3", "--room", "--key-file", "3"];
        assert_eq!(parsed(&words), Ok(Command::Edit(Which::Room, from)));
        let words = ["edit", "--passphrase-fd", "0"];
        let refused = parsed(&words).expect_err("the questions need it");
        assert!(refused.contains("standard input"), "{refused}");
        let _refused = parsed(&["path", "--key-file", "3"]).expect_err("it reads no key");
    }
}
