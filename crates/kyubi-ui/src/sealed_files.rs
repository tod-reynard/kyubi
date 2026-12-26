// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sealed settings that another program changed while kyubi runs, such as
//! `kyubi config edit` (D623;
//! [configuration.md, Editing from a terminal](../../../docs/configuration.md#editing-from-a-terminal)).
//!
//! What a report leads to is a look at the files, and one that finds what the
//! store holds changes nothing, as after a write of kyubi's own.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use gpui::{App, Global};
use kyubi_matrix::log_events;

use crate::file_watch::{self, Changed, FileWatch};
use crate::live_files::FilesRead;
use crate::settings::SettingsGlobal;
use crate::text_edit::{at_start, later};

/// The files looked for, in an account's data directory.
const SETTINGS: &str = "settings.enc";
const ROOMS: &str = "rooms.enc";

const NOT_WATCHED: &str = "Kyubi cannot watch the accounts' settings. What kyubi config edit \
                           changes applies from the next start";

/// Counts the changes that came from outside the window's own controls, for
/// the workspaces to observe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SealedRead {
    /// An account's settings are others now.
    pub accounts: u64,
    /// A file of room settings may be another one. Only the account's actor
    /// can say, which has the key.
    pub rooms: u64,
    /// A session of `crate::text_edit` has something new to say, or ended.
    pub texts: u64,
}

impl Global for SealedRead {}

/// The watch over the accounts' data directories.
struct Sealed {
    data: PathBuf,
    accounts: Vec<String>,
    watch: Option<FileWatch>,
}

impl Global for Sealed {}

/// Notices changes of the sealed settings under `data` from here on, for the
/// accounts the store knows now and those it learns of.
pub fn install(data: &Path, cx: &mut App) {
    cx.set_global(Sealed {
        data: data.to_owned(),
        accounts: Vec::new(),
        watch: None,
    });
    cx.observe_global::<SettingsGlobal>(follow).detach();
    follow(cx);
}

/// Watches the directories of the accounts there are now, and looks at them.
/// One that cannot be watched is read at the start alone, and the user is
/// told.
fn follow(cx: &mut App) {
    let Some(settings) = cx.try_global::<SettingsGlobal>() else {
        return;
    };
    let accounts: Vec<String> = settings.0.accounts().map(|(a, _)| a.to_owned()).collect();
    let sealed = cx.global::<Sealed>();
    if sealed.accounts == accounts {
        return;
    }
    let directory = |acct: &String| sealed.data.join("accounts").join(acct);
    let directories: Vec<PathBuf> = accounts.iter().map(directory).collect();
    if directories.is_empty() {
        let sealed = cx.global_mut::<Sealed>();
        sealed.accounts = accounts;
        sealed.watch = None;
        return;
    }
    let watch = file_watch::watch(&directories, cx, heard).ok();
    let whole = watch.as_ref().is_some_and(FileWatch::whole);
    let sealed = cx.global_mut::<Sealed>();
    sealed.accounts = accounts;
    sealed.watch = watch;
    if !whole {
        tracing::warn!(
            name: log_events::CONFIG_FILES_NOT_WATCHED,
            "sealed settings not watched"
        );
        cx.set_global(FilesRead {
            text: NOT_WATCHED.to_owned(),
            wrong: true,
        });
    }
    // For what was sealed before the watch began.
    look_again(true, true, cx);
}

fn heard(changed: &Changed, cx: &mut App) {
    let any = |name: &str| match changed {
        Changed::Paths(paths) => paths
            .iter()
            .any(|p| p.file_name() == Some(OsStr::new(name))),
        Changed::Any => true,
    };
    look_again(any(SETTINGS), any(ROOMS), cx);
}

/// Reads the accounts' settings again, and has their actors do so with their
/// rooms'.
pub(crate) fn look_again(accounts: bool, rooms: bool, cx: &mut App) {
    if accounts && cx.has_global::<SettingsGlobal>() {
        let accounts = cx.global::<SettingsGlobal>().0.accounts();
        let accounts: Vec<String> = accounts.map(|(acct, _)| acct.to_owned()).collect();
        let before: Vec<_> = accounts.iter().map(|a| at_start(a, cx)).collect();
        // A schema missing from the build is the one error, and the start
        // would have failed by it.
        let changed = cx
            .global_mut::<SettingsGlobal>()
            .0
            .refresh_accounts()
            .unwrap_or(false);
        if changed {
            accounts_changed(cx);
            let mut waits: Vec<String> = accounts
                .iter()
                .zip(before)
                .flat_map(|(acct, before)| later(acct, before, cx))
                .collect();
            waits.sort();
            waits.dedup();
            if !waits.is_empty() {
                cx.set_global(FilesRead {
                    text: format!(
                        "Account settings were changed outside Kyubi. {}",
                        waits.join("; ")
                    ),
                    wrong: false,
                });
            }
        }
    }
    if rooms {
        cx.default_global::<SealedRead>().rooms += 1;
    }
}

/// Has the workspaces read again what they take from the accounts' settings.
pub(crate) fn accounts_changed(cx: &mut App) {
    cx.default_global::<SealedRead>().accounts += 1;
}
