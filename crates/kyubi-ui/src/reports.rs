// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The reports of freezes and crashes, as the window knows them (D1160;
//! [privacy-and-security.md](../../docs/privacy-and-security.md#reports-of-freezes-and-crashes)):
//! `kyubi` writes and reads them, and the list of reports
//! (`workspace/freeze_reports.rs`) shows, copies and deletes them.

use std::sync::Arc;

/// What a report is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportKind {
    /// The window answered nothing for so many seconds, or kyubi ended
    /// meanwhile.
    Freeze {
        /// How long at least, where it was over.
        seconds: Option<u64>,
    },
    /// Kyubi's code panicked.
    Panic,
    /// A file that could not be read.
    Unreadable,
}

/// One report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// Its file's name, which says when it was and nothing else.
    pub name: String,
    /// What it is of.
    pub kind: ReportKind,
    /// When it began, in Unix milliseconds, where that could be read.
    pub at_ms: Option<u64>,
    /// All it holds, as lines of text. It names no account, person, room or
    /// address.
    pub text: String,
}

/// The reports on this computer. Each call reads or changes files, so it is
/// made off the window's thread.
pub trait Reports: Send + Sync {
    /// Every report, the newest first, or nothing if their folder could not be
    /// read.
    fn all(&self) -> Option<Vec<Report>>;

    /// Deletes the report whose file has this name, and says whether it is
    /// gone.
    fn delete(&self, name: &str) -> bool;
}

/// What the list of reports asks. Without one there are none.
#[derive(Clone)]
pub struct ReportsGlobal(pub Arc<dyn Reports>);

impl gpui::Global for ReportsGlobal {}
