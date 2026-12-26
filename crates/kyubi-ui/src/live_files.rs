// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The settings and keymap files, read again when they change while kyubi
//! runs ([configuration.md, Watching files](../../../docs/configuration.md#watching-files)).
//!
//! Every report leads to the same look at all the files, and one that finds
//! them as the store holds them changes nothing, which is what a write of
//! kyubi's own comes to. What a look finds goes into the settings store,
//! whose observers act on it as on a change made in the settings view: an
//! account that `network.require_tor` refuses now is disconnected in the
//! same turn. The stage and the workspaces hear of it through [`FilesRead`].
//!
//! A file that is gone, empty or cannot be opened may be one that a text
//! editor is saving just now. Its settings hold until a second look, a
//! second later, finds the same; no other file waits for it.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use gpui::{App, Global, Task};
use kyubi_matrix::log_events;
use kyubi_settings::look::Look;
use kyubi_settings::read::Severity;
use kyubi_settings::store::{Context, FileId, ScopeFile, Settings};
use serde_json::Value;

use crate::file_watch::{self, Changed, FileWatch};
use crate::keymap::user;
use crate::settings::SettingsGlobal;
use crate::settings_editor::{ModuleNotes, file_label};

/// How long after a look that found a file gone the next one is made.
const AGAIN: Duration = Duration::from_secs(1);

/// What is said where the system reports no changes of some of the files.
const NOT_WATCHED: &str = "Some settings files cannot be watched: what you save in them is in \
                           use once Kyubi starts again";

/// The settings read once, when kyubi starts.
pub(crate) const AT_START: [&str; 5] = [
    "keymap.preset",
    "log.filter",
    "network.tor.bridges",
    "network.tor.detect_environment",
    "privacy.timing.startup_delay_max_secs",
];

/// The settings read when a profile is activated.
pub(crate) const AT_ACTIVATION: [&str; 1] = ["privacy.timing.within_profile"];

/// The settings an account's client is built with, beside those that feature
/// modules name.
pub(crate) const AT_ACCOUNT_START: [&str; 4] = [
    "encryption.backup_download",
    "encryption.receive_from",
    "encryption.send_to",
    "network.direct.ipv4_only",
];

/// What the last look that found a change has to say, for the window's
/// status line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilesRead {
    /// The words.
    pub text: String,
    /// Whether they say that something is wrong with a file.
    pub wrong: bool,
}

impl Global for FilesRead {}

/// The watch over the files.
#[derive(Default)]
struct LiveFiles {
    /// Whether the directories are watched. A test makes its reports itself.
    follows: bool,
    /// The directories the watch was made for; none before the first.
    directories: Option<Vec<PathBuf>>,
    /// A watched directory itself was reported, so it may be another one
    /// under the same name, which the watch does not see.
    replaced: bool,
    watch: Option<FileWatch>,
    /// The second look, while one is due.
    again: Option<Task<()>>,
}

impl Global for LiveFiles {}

/// Reads the files again from here on whenever they change. The store and
/// the keymap must be in place. Makes the configuration directory, which the
/// first start of all does not find: what is not there cannot be watched.
pub fn install(cx: &mut App) {
    if let Some(settings) = cx.try_global::<SettingsGlobal>() {
        // Without it nothing is watched, and that is said.
        let _made = std::fs::create_dir_all(settings.0.config_dir());
    }
    cx.set_global(LiveFiles {
        follows: true,
        ..LiveFiles::default()
    });
    follow(cx);
}

/// Watches the directories that hold the files now. Where the system will
/// not, the files are read at the start alone, as they were before. A new
/// watch is followed by a look, for what was saved before it began.
fn follow(cx: &mut App) {
    if cx
        .try_global::<LiveFiles>()
        .is_none_or(|live| !live.follows)
    {
        return;
    }
    let Some(settings) = cx.try_global::<SettingsGlobal>() else {
        return;
    };
    let directories = settings.0.watched();
    let live = cx.global_mut::<LiveFiles>();
    if live.directories.as_ref() == Some(&directories) && !live.replaced {
        return;
    }
    let watch = file_watch::watch(&directories, cx, heard);
    let unwatched = match &watch {
        Ok(watch) => watch.unwatched(),
        Err(error) => Some(error.0),
    };
    let watch = watch.ok();
    let watched = watch.is_some();
    let live = cx.global_mut::<LiveFiles>();
    live.directories = Some(directories);
    live.replaced = false;
    // The watch before still hears of what it can.
    if watched {
        live.watch = watch;
    }
    if let Some(why) = unwatched {
        tracing::warn!(name: log_events::CONFIG_FILES_NOT_WATCHED, some = watched, why);
        cx.set_global(FilesRead {
            text: NOT_WATCHED.to_owned(),
            wrong: true,
        });
    }
    if watched {
        look_again(cx);
    }
}

/// A report of the watch.
fn heard(changed: &Changed, cx: &mut App) {
    let live = cx.default_global::<LiveFiles>();
    live.replaced |= match changed {
        Changed::Paths(paths) => {
            let mut watched = live.directories.iter().flatten();
            watched.any(|d| paths.contains(d))
        }
        Changed::Any => true,
    };
    look_again(cx);
}

/// The files a look found gone, for the next one to find gone too.
#[derive(Debug, Default)]
struct Gone {
    settings: Vec<FileId>,
    keymap: bool,
}

/// Looks at the files again, and takes what they hold.
pub(crate) fn look_again(cx: &mut App) {
    look_after(&Gone::default(), cx);
}

/// As [`look_again`], a while after a look that found `gone` gone: they are
/// believed to be if they still are. A file that is gone only now waits for
/// another look, and nothing else waits for it.
fn look_after(gone: &Gone, cx: &mut App) {
    let Some(settings) = cx.try_global::<SettingsGlobal>() else {
        return;
    };
    let look = settings.0.look();
    let keymap = user::look(cx);
    let now = Gone {
        settings: look.lost().to_vec(),
        keymap: keymap.lost(),
    };
    let news = now.settings.iter().filter(|id| !gone.settings.contains(id));
    let news: Vec<FileId> = news.cloned().collect();
    let keymap_news = now.keymap && !gone.keymap;
    let look = look.without(&news, &settings.0);
    let again = (!news.is_empty() || keymap_news).then(|| {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(AGAIN).await;
            cx.update(|cx| look_after(&now, cx));
        })
    });
    cx.default_global::<LiveFiles>().again = again;
    take(look, cx);
    if !keymap_news {
        keymap.take(cx);
    }
    follow(cx);
}

/// Puts what a look found in the store, and says so.
fn take(look: Look, cx: &mut App) {
    let changed: Vec<FileId> = look.changed().to_vec();
    if changed.is_empty() {
        return;
    }
    let late = late_settings(cx);
    let before = values(&late, cx);
    cx.global_mut::<SettingsGlobal>().0.take(look);
    let waiting: Vec<Late> = late
        .into_iter()
        .zip(before.into_iter().zip(values(&late_settings(cx), cx)))
        .filter(|(_, (before, now))| differs(before, now))
        .map(|(late, _)| late)
        .collect();
    let settings = &cx.global::<SettingsGlobal>().0;
    let said = said(settings, &changed, &waiting);
    cx.set_global(said);
}

/// A setting that a running kyubi does not follow.
#[derive(Debug, Clone, Copy)]
struct Late {
    key: &'static str,
    /// Since when a change of it is in use, as [`said`] puts it.
    when: &'static str,
}

/// When the settings of the lists above change.
const WHEN: [&str; 3] = [
    "once Kyubi starts again",
    "when its profile is next activated",
    "at an account's next start",
];

fn late_settings(cx: &App) -> Vec<Late> {
    let modules = ModuleNotes::installed(cx, &|_| false).next_start;
    let of_account: Vec<_> = AT_ACCOUNT_START.into_iter().chain(modules).collect();
    let lists = [AT_START.to_vec(), AT_ACTIVATION.to_vec(), of_account];
    let late = |(when, keys): (&'static str, Vec<&'static str>)| {
        keys.into_iter().map(move |key| Late { key, when })
    };
    WHEN.into_iter().zip(lists).flat_map(late).collect()
}

/// What each of `late` is, by profile.
fn values(late: &[Late], cx: &App) -> Vec<BTreeMap<String, Value>> {
    let settings = &cx.global::<SettingsGlobal>().0;
    let profiles = settings.profiles();
    let in_each = |key: &str| {
        let value = |profile: &String| {
            let stack = settings.stack(&Context::Window { profile }).ok()?;
            Some((profile.clone(), stack.get(key).ok()?.value))
        };
        profiles.iter().filter_map(value).collect()
    };
    late.iter().map(|late| in_each(late.key)).collect()
}

/// Whether a profile that is in both has another value now.
fn differs(before: &BTreeMap<String, Value>, now: &BTreeMap<String, Value>) -> bool {
    let other = |(profile, value)| now.get(profile).is_some_and(|now| now != value);
    before.iter().any(other)
}

/// What is wrong with a file, for the status line: where, and in which
/// setting. It holds no word of the file, which may name a person or a room.
fn mistake(file: &ScopeFile) -> Option<String> {
    let of = |severity| file.diagnostics.iter().find(|d| d.severity == severity);
    let first = of(Severity::Error).or_else(|| of(Severity::Warning))?;
    let whose = file_label(&file.id);
    let line = first.start.line;
    let what = match (first.code, first.key) {
        ("syntax", _) => format!("The settings for {whose} cannot be read, from line {line} on"),
        ("two-files", _) => format!("There is more than one settings file for {whose}"),
        ("not-a-file" | "unreadable", _) => {
            format!("The settings file for {whose} cannot be opened")
        }
        (_, Some(key)) => {
            return Some(format!(
                "Line {line} of the settings for {whose} has a mistake in {key}. {REST}"
            ));
        }
        (_, None) => {
            return Some(format!(
                "Line {line} of the settings for {whose} has a mistake. {REST}"
            ));
        }
    };
    Some(format!(
        "{what}. Until that is fixed, the last ones stay in use"
    ))
}

/// What is said of a file with a mistake in one place.
const REST: &str = "The rest is in use. Run \"kyubi config check\" to see more";

/// The words for a look that found `changed`.
fn said(settings: &Settings, changed: &[FileId], waiting: &[Late]) -> FilesRead {
    let mut files = changed.iter().filter_map(|id| settings.file(id));
    let wrong = files.find_map(mistake);
    if let Some(text) = wrong {
        return FilesRead { text, wrong: true };
    }
    let title = |late: &Late| settings.registry().get(late.key).map(|meta| meta.title);
    let mut text = "Settings read again".to_owned();
    for when in WHEN {
        let titles: Vec<&str> = waiting
            .iter()
            .filter(|late| late.when == when)
            .filter_map(title)
            .collect();
        if !titles.is_empty() {
            text = format!("{text}. Changes {when}: {}", titles.join(", "));
        }
    }
    FilesRead { text, wrong: false }
}
