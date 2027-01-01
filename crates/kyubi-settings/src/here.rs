// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whether opening a file stays on this computer (D1007).
//!
//! On Windows a path can name another computer, `\\host\share\picture.png`,
//! and so can a link on the way to a file. Even asking whether such a file is
//! there makes the system connect to that computer, past Tor and every proxy,
//! and may show it a proof of the user's Windows password. So a path that
//! somebody else can have written, in a setting to paste or in a theme, is
//! asked about here before anything touches it.
//!
//! Elsewhere no path names a computer that the user has not mounted, and
//! nothing is refused. Neither is a drive letter that the user has given to
//! a folder on another computer: Windows itself connects to that one.
//!
//! EX-5: this reads paths and links, and refuses all that it does not know
//! as this computer's.

use std::io;
use std::path::{Component, Path, PathBuf, Prefix};

use crate::theme::THEMES_DIR;

/// The most links on the way to one file.
const MOST_LINKS: usize = 40;

/// The most folders of fonts in one theme.
const MOST_FOLDERS: usize = 1000;

/// Whether opening `path` could reach another computer, for the user whose
/// settings are in `config`. Follows no link to find out. A folder of
/// settings that is itself on another computer, as companies have it, is the
/// user's own, and so are the themes in it.
#[must_use]
pub fn leads_away(path: &Path, config: &Path) -> bool {
    cfg!(windows) && away_from(path, config, &is_far)
}

/// [`leads_away`], with `far` saying which paths are another computer's.
fn away_from(path: &Path, config: &Path, far: &dyn Fn(&Path) -> bool) -> bool {
    let path = plain(path);
    let themes = config.join(THEMES_DIR);
    // The user made the folder of the themes, so it may be a link of theirs.
    // Some drives can't say where it really is; then it is a path like others.
    if let Ok(inside) = path.strip_prefix(plain(&themes))
        && let Ok(real) = themes.canonicalize()
    {
        return away(&real.join(inside), &|path| {
            far(path) && !path.starts_with(&real)
        });
    }
    away(&path, far)
}

/// Whether `path`, or what a link on the way names, is `far`.
fn away(path: &Path, far: &dyn Fn(&Path) -> bool) -> bool {
    let mut path = plain(path);
    for _ in 0..=MOST_LINKS {
        if far(&path) || (cfg!(windows) && is_ambiguous(&path)) {
            return true;
        }
        match past_first_link(&path) {
            None => return false,
            Some(Ok(next)) => path = plain(&next),
            Some(Err(_unread)) => return true,
        }
    }
    true
}

/// `path` with its first link replaced by what that names, or none if it has
/// no link. All before that link is no link, so asking stays here.
fn past_first_link(path: &Path) -> Option<io::Result<PathBuf>> {
    let mut at = PathBuf::new();
    let mut parts = path.components();
    while let Some(part) = parts.next() {
        at.push(part);
        if !matches!(part, Component::Normal(_)) {
            continue;
        }
        match std::fs::symlink_metadata(&at) {
            Ok(facts) if facts.file_type().is_symlink() => {}
            Ok(_) => continue,
            // Nothing is there, so nothing leads on from there either.
            Err(e) if is_nothing(&e) => return None,
            Err(e) => return Some(Err(e)),
        }
        return Some(std::fs::read_link(&at).and_then(|target| {
            // A drive's root and one of the system's own names, such as
            // `\Device\Mup\host`, are written alike in a link of Windows.
            if cfg!(windows) && target.has_root() && !target.is_absolute() {
                return Err(io::ErrorKind::Unsupported.into());
            }
            at.pop();
            Ok(at.join(target).join(parts.as_path()))
        }));
    }
    None
}

/// Whether an error says that there is no such file or folder.
fn is_nothing(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

/// Whether a part of `path` ends with a dot or a space. Windows takes those
/// away from some paths and not from others, so that the file asked about
/// here might not be the one that is opened.
fn is_ambiguous(path: &Path) -> bool {
    path.components().any(|part| match part {
        Component::Normal(name) => {
            let name = name.to_string_lossy();
            name.ends_with(['.', ' '])
        }
        _ => false,
    })
}

/// `path` without `..`, which Windows takes away with the part before it
/// ahead of following any link.
fn plain(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        if part == Component::ParentDir {
            plain.pop();
        } else {
            plain.push(part);
        }
    }
    plain
}

/// Whether a path of Windows is not known to be on a drive of this computer:
/// a share, a device, a path from no drive's root.
fn is_far(path: &Path) -> bool {
    let on_drive = match path.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(_) | Prefix::VerbatimDisk(_) => true,
            // A drive that is a folder of another, without a letter.
            Prefix::Verbatim(name) => name.to_string_lossy().starts_with("Volume{"),
            _ => false,
        },
        _ => false,
    };
    !on_drive || !path.has_root()
}

/// Whether nothing that Kyubi reads of the theme in `dir`, a folder of
/// [`THEMES_DIR`] in `config`, leads to another computer.
pub(crate) fn theme_stays(dir: &Path, config: &Path) -> bool {
    !cfg!(windows) || stays(dir, &|path| leads_away(path, config))
}

/// [`theme_stays`], with `away` for [`leads_away`]. What can't be read counts
/// as leading away, and what isn't there as staying.
fn stays(dir: &Path, away: &dyn Fn(&Path) -> bool) -> bool {
    use crate::theme::{FONTS_DIR, ICONS_DIR, IMAGES_DIR};
    let fonts = dir.join(FONTS_DIR);
    let mut folders = vec![dir.to_path_buf(), dir.join(ICONS_DIR), dir.join(IMAGES_DIR)];
    folders.push(fonts.clone());
    while let Some(folder) = folders.pop() {
        if away(&folder) || folders.len() > MOST_FOLDERS {
            return false;
        }
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(e) if is_nothing(&e) => continue,
            Err(_unread) => return false,
        };
        for entry in entries {
            let kind = entry.and_then(|entry| Ok((entry.file_type()?, entry.path())));
            let Ok((kind, path)) = kind else {
                return false;
            };
            if kind.is_symlink() && away(&path) {
                return false;
            }
            if folder == fonts && !kind.is_file() {
                folders.push(path);
            }
        }
    }
    true
}

#[cfg(test)]
#[path = "here_tests.rs"]
mod tests;
