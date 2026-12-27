// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The user's own themes, read again when one of their files is saved
//! ([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#theme-files-and-tokens)).
//!
//! Every report leads to the same read of all of them, and one that finds
//! them as the library has them changes nothing, which is what a save of the
//! theme editor's own comes to. One that is gone or empty may be one that a text
//! editor is saving just now: it stays until a second read, a second later,
//! finds it gone too.
//!
//! A report about a picture or a font has those read again as well. The
//! windows show what they have until that is done.

use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use gpui::{App, Global, Task};
use kyubi_matrix::log_events;
use kyubi_settings::theme::{FONTS_DIR, IMAGES_DIR, THEMES_DIR, theme_dirs};

use super::brought::AssetsLooked;
use super::{behind, brought, library};
use crate::file_watch::{self, Changed, FileWatch};
use crate::settings::SettingsGlobal;

/// How long after a read that found a theme gone the next one is made.
const AGAIN: Duration = Duration::from_secs(1);

/// The user's own themes were read again and say something else now. The
/// workspaces draw in them.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ThemesRead;

impl Global for ThemesRead {}

#[derive(Default)]
struct LiveThemes {
    /// Whether the directories are watched. A test makes its reports itself.
    follows: bool,
    /// The directories the watch was made for; none before the first.
    directories: Option<Vec<PathBuf>>,
    /// A watched directory itself was reported, so it may be another one
    /// under the same name, which the watch does not see.
    replaced: bool,
    watch: Option<FileWatch>,
    /// The second read, while one is due.
    again: Option<Task<()>>,
}

impl Global for LiveThemes {}

/// Reads the themes again from here on whenever their files change. The
/// settings must be in place, and their directory made.
pub fn install(cx: &mut App) {
    cx.set_global(LiveThemes {
        follows: true,
        ..LiveThemes::default()
    });
    follow(cx);
}

pub(super) fn config_dir(cx: &App) -> Option<PathBuf> {
    let settings = cx.try_global::<SettingsGlobal>()?;
    Some(settings.0.config_dir().to_path_buf())
}

/// Watches the directories the themes are in now, and the one that
/// `themes/` is made in. Where the system will not, "Read your themes again"
/// is what is left. A new watch is followed by a read, for what was saved
/// before it began.
fn follow(cx: &mut App) {
    let Some(config) = config_dir(cx) else {
        return;
    };
    let Some(live) = cx.try_global::<LiveThemes>().filter(|live| live.follows) else {
        return;
    };
    let directories = watched(&config);
    if live.directories.as_ref() == Some(&directories) && !live.replaced {
        return;
    }
    let watch = file_watch::watch(&directories, cx, heard).ok();
    if !watch.as_ref().is_some_and(FileWatch::whole) {
        tracing::warn!(
            name: log_events::CONFIG_FILES_NOT_WATCHED,
            "configuration files not watched"
        );
    }
    let live = cx.global_mut::<LiveThemes>();
    live.directories = Some(directories);
    live.replaced = false;
    // The watch before still hears of what it can.
    if watch.is_some() {
        live.watch = watch;
        look_again(cx);
        assets_again(cx);
    }
}

/// The real directories to watch, in order: `config` and those of the themes.
fn watched(config: &Path) -> Vec<PathBuf> {
    let all = std::iter::once(config.to_path_buf()).chain(theme_dirs(config));
    let mut real: Vec<PathBuf> = all
        .filter_map(|dir| std::fs::canonicalize(dir).ok())
        .collect();
    real.sort();
    real.dedup();
    real
}

/// A report of the watch. The directory of the settings is watched for
/// `themes/` alone.
pub(crate) fn heard(changed: &Changed, cx: &mut App) {
    let Some(config) = config_dir(cx).and_then(|dir| std::fs::canonicalize(dir).ok()) else {
        return;
    };
    let live = cx.default_global::<LiveThemes>();
    let mut assets = true;
    if let Changed::Paths(paths) = changed {
        let themes = config.join(THEMES_DIR);
        let of_themes = |path: &&PathBuf| {
            **path == config || **path == themes || path.parent() != Some(config.as_path())
        };
        let told: Vec<&PathBuf> = paths.iter().filter(of_themes).collect();
        if told.is_empty() {
            return;
        }
        let mut watched = live.directories.iter().flatten();
        live.replaced |= watched.any(|dir| told.contains(&dir));
        assets = told.iter().any(|path| is_of_assets(path, &config));
    } else {
        live.replaced = true;
    }
    look_again(cx);
    if assets {
        assets_again(cx);
    }
}

/// Whether `path` is one of a theme's pictures or fonts, or a directory of
/// them. A theme's directory may be a link out of `config`.
fn is_of_assets(path: &Path, config: &Path) -> bool {
    let inside = path.strip_prefix(config).unwrap_or(path);
    let mut names = inside.components().map(Component::as_os_str);
    names.any(|name| name == IMAGES_DIR || name == FONTS_DIR)
}

/// Has the pictures and the fonts of themes read again. Nothing is said of
/// it: it shows, and what is wrong with one is a fault of its own.
pub(crate) fn assets_again(cx: &mut App) {
    behind::read_again();
    brought::read_again(cx);
    cx.set_global(AssetsLooked);
}

/// Reads the themes again, and has them drawn if they say something else.
pub(crate) fn look_again(cx: &mut App) {
    look_after(&[], cx);
}

/// As [`look_again`], a while after a read that found `gone` gone.
fn look_after(gone: &[String], cx: &mut App) {
    let Some(config) = config_dir(cx) else {
        return;
    };
    let now = library::look(&config, gone);
    let again = (!now.held.is_empty()).then(|| {
        let gone = now.held;
        cx.spawn(async move |cx| {
            cx.background_executor().timer(AGAIN).await;
            cx.update(|cx| look_after(&gone, cx));
        })
    });
    cx.default_global::<LiveThemes>().again = again;
    if now.changed {
        cx.set_global(ThemesRead);
    }
    follow(cx);
}
