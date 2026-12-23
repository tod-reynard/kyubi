// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi config check`: every scope file through the reading pipeline,
//! without the GUI, accounts or network, and its diagnostics as text or JSON
//! ([configuration.md, Where diagnostics appear](../../../docs/configuration.md#where-diagnostics-appear)).
//!
//! The binary loads the store, calls [`report`], prints [`Report::text`] or
//! [`Report::json`] and exits non-zero when [`Report::has_errors`].
//! Paths are printed relative to `<config>`, so no output carries a path
//! that reveals a username; the machine policy file is printed as
//! `<machine>/` and its file name.

use std::path::Path;

use serde_json::{Value, json};

use crate::read::{Diagnostic, Severity};
use crate::store::{FileId, Settings};

/// A scope the check may be limited to (`--scope`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeFilter {
    /// The application file.
    Application,
    /// Every profile's file.
    Profile,
    /// Every account's file.
    Account,
    /// The two policy files.
    Policy,
    /// The keymap file, whose diagnostics the caller adds: what its entries
    /// mean is not known here.
    Keymap,
}

impl ScopeFilter {
    /// The filter a `--scope` word names.
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "application" => Some(Self::Application),
            "profile" => Some(Self::Profile),
            "account" => Some(Self::Account),
            "policy" => Some(Self::Policy),
            "keymap" => Some(Self::Keymap),
            _ => None,
        }
    }

    fn admits(self, id: &FileId) -> bool {
        matches!(
            (self, id),
            (Self::Application, FileId::Application)
                | (Self::Profile, FileId::Profile(_))
                | (Self::Account, FileId::Account(_) | FileId::Rooms(_))
                | (Self::Policy, FileId::UserPolicy | FileId::MachinePolicy)
        )
    }
}

/// One file's problems.
#[derive(Debug, Clone)]
pub struct FileReport {
    /// The file, relative to `<config>`.
    pub name: String,
    /// Its diagnostics, in file order.
    pub diagnostics: Vec<Diagnostic>,
}

/// What `kyubi config check` prints.
#[derive(Debug, Clone, Default)]
pub struct Report {
    /// The files with problems.
    pub files: Vec<FileReport>,
}

fn severity(s: Severity) -> &'static str {
    match s {
        Severity::Info => "info",
        Severity::Warning => "warning",
        Severity::Error => "error",
    }
}

fn relative(config: &Path, machine: Option<&Path>, path: &Path) -> String {
    if let Ok(rest) = path.strip_prefix(config) {
        return rest
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
    }
    if let Some(machine) = machine
        && let Ok(rest) = path.strip_prefix(machine)
    {
        return format!("<machine>/{}", rest.to_string_lossy());
    }
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// The scope a file without a path stands for, as a name.
fn scope_name(id: &FileId) -> String {
    match id {
        FileId::Application => "settings".to_owned(),
        FileId::Profile(name) => format!("profiles/{name}/settings"),
        FileId::Account(acct) => format!("accounts/{acct}/settings"),
        FileId::Rooms(acct) => format!("accounts/{acct}/rooms"),
        FileId::UserPolicy => "policy".to_owned(),
        FileId::MachinePolicy => "<machine>/policy".to_owned(),
    }
}

/// Collects every scope file's diagnostics, limited to `scope` if given.
pub fn report(settings: &Settings, scope: Option<ScopeFilter>) -> Report {
    let config = settings.config_dir();
    let machine = settings.machine_dir();
    let files = settings
        .files()
        .filter(|f| scope.is_none_or(|s| s.admits(&f.id)))
        .filter(|f| !f.diagnostics.is_empty())
        .map(|f| FileReport {
            name: f
                .path
                .as_deref()
                .map_or_else(|| scope_name(&f.id), |p| relative(config, machine, p)),
            diagnostics: f.diagnostics.clone(),
        })
        .collect();
    Report { files }
}

impl Report {
    /// Whether any file has an error.
    pub fn has_errors(&self) -> bool {
        self.files
            .iter()
            .any(|f| f.diagnostics.iter().any(|d| d.severity == Severity::Error))
    }

    /// One line per diagnostic: `file:line:column: severity[code]: message`.
    pub fn text(&self) -> String {
        self.files
            .iter()
            .flat_map(|file| {
                file.diagnostics.iter().map(move |d| {
                    format!(
                        "{}:{}:{}: {}[{}]: {}\n",
                        file.name,
                        d.start.line,
                        d.start.column,
                        severity(d.severity),
                        d.code,
                        d.message
                    )
                })
            })
            .collect()
    }

    /// The report for scripts and agents (`--format json`).
    pub fn json(&self) -> Value {
        json!({
            "errors": self.files.iter().flat_map(|f| &f.diagnostics)
                .filter(|d| d.severity == Severity::Error).count(),
            "files": self.files.iter().map(|f| json!({
                "file": f.name,
                "diagnostics": f.diagnostics.iter().map(|d| json!({
                    "line": d.start.line,
                    "column": d.start.column,
                    "severity": severity(d.severity),
                    "code": d.code,
                    "key": d.key,
                    "message": d.message,
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        })
    }
}
