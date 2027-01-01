// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The picture behind the window (D1004): finding the one a theme names in
//! its own folder, reading one, and copying the user's into a theme. Nothing
//! here decodes a picture: it may come from a stranger, and only the
//! locked-down process looks into it (D841).

use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{SaveError, Theme, is_plain_name};
use crate::here::leads_away;
use crate::write::{io, write_atomic};

/// The key of the setting.
pub const PICTURE: &str = "appearance.window.picture";
/// Its value for no picture, also where a theme has one.
pub const NO_PICTURE: &str = "none";
/// The directory of a theme's pictures, beside its file.
pub const IMAGES_DIR: &str = "images";
/// The most bytes of a picture that are read.
pub const MAX_PICTURE_BYTES: u64 = 32 * 1024 * 1024;

/// What a copy is called, before its ending.
const COPY: &str = "background";
/// The endings a picture can have, each with what such a file has where.
const KINDS: [(&str, usize, &[u8]); 4] = [
    ("png", 0, b"\x89PNG\r\n\x1a\n"),
    ("jpg", 0, b"\xff\xd8\xff"),
    ("gif", 0, b"GIF8"),
    ("webp", 8, b"WEBP"),
];

/// Gives each picture that `theme`, read from `dir`, names its whole path, or
/// takes it out of the theme and says what is wrong with it.
pub(super) fn place(theme: &mut Theme, dir: &Path) -> Result<(), String> {
    let platforms = theme.platforms.values_mut().map(|own| &mut own.settings);
    // All of them, whether or not one before was wrong.
    let placed: Vec<Result<(), String>> = std::iter::once(&mut theme.settings)
        .chain(platforms)
        .map(|settings| place_one(settings, dir))
        .collect();
    placed.into_iter().collect()
}

fn place_one(settings: &mut BTreeMap<&'static str, Value>, dir: &Path) -> Result<(), String> {
    let Some(name) = settings.get(PICTURE).and_then(Value::as_str) else {
        return Ok(());
    };
    if name.is_empty() || name == NO_PICTURE {
        return Ok(());
    }
    let found = find(dir, name).map(|path| path.to_str().map(Value::from));
    let why = match found {
        Ok(Some(path)) => {
            settings.insert(PICTURE, path);
            return Ok(());
        }
        Ok(None) => "it lies in a folder whose name is not Unicode",
        Err(why) => why,
    };
    settings.remove(PICTURE);
    Err(format!("window.picture: {why}"))
}

/// The file `name` among the pictures of the theme in `dir`: a plain name,
/// and no link that leads out of the theme (D887).
fn find(dir: &Path, name: &str) -> Result<PathBuf, &'static str> {
    if !is_plain_name(name) {
        return Err("it wants the plain name of a file in the theme's images folder");
    }
    let path = dir.join(IMAGES_DIR).join(name);
    let real = path.canonicalize();
    let inside = |real: &PathBuf| dir.canonicalize().is_ok_and(|dir| real.starts_with(dir));
    match real {
        Ok(real) if !inside(&real) => Err("the file is a link out of the theme"),
        Ok(real) if real.is_file() => Ok(path),
        _ => Err("the theme's images folder has no such file"),
    }
}

/// The bytes of the picture at `path`, for the user whose settings are in
/// `config`.
///
/// # Errors
///
/// It may be on another computer, which is not asked then (D1007), is no
/// ordinary file, can't be read or is larger than [`MAX_PICTURE_BYTES`]; the
/// text says which.
pub fn read_picture(path: &Path, config: &Path) -> Result<Vec<u8>, &'static str> {
    if leads_away(path, config) {
        return Err("the file is not on a drive of this computer; copy it to one first");
    }
    // Asked first, since opening a pipe or a device may wait for good.
    if !path.is_file() {
        return Err("there is no such file");
    }
    let mut bytes = Vec::new();
    let read = std::fs::File::open(path)
        .and_then(|file| file.take(MAX_PICTURE_BYTES + 1).read_to_end(&mut bytes));
    match read {
        Err(_) => Err("the file cannot be read"),
        Ok(n) if u64::try_from(n).is_ok_and(|n| n > MAX_PICTURE_BYTES) => {
            Err("the file is larger than 32 MiB")
        }
        Ok(_) => Ok(bytes),
    }
}

/// Copies the picture whose path `value` holds into the theme in `dir`, a
/// folder of the themes in `config`, and
/// has `value` name the copy. The copy doesn't have the name of the file, so
/// a theme that is passed on doesn't tell it.
pub(super) fn bring(value: &mut Value, dir: &Path, config: &Path) -> Result<(), SaveError> {
    let Some(path) = value.as_str() else {
        return Err(SaveError::NotGiven);
    };
    if path.is_empty() || path == NO_PICTURE {
        return Ok(());
    }
    let from = Path::new(path);
    if !from.is_absolute() {
        return Err(SaveError::Picture("its path is not a whole one"));
    }
    let images = dir.join(IMAGES_DIR);
    if from.parent() == Some(images.as_path())
        && let Some(name) = from.file_name().and_then(|name| name.to_str())
        && find(dir, name).is_ok()
    {
        *value = name.into();
        return Ok(());
    }
    let bytes = read_picture(from, config).map_err(SaveError::Picture)?;
    let has = |at: usize, mark: &[u8]| bytes.get(at..).is_some_and(|rest| rest.starts_with(mark));
    let kind = KINDS.iter().find(|(_, at, mark)| has(*at, mark));
    let Some((ending, ..)) = kind else {
        return Err(SaveError::Picture(
            "Kyubi knows PNG, JPEG, WebP and GIF there",
        ));
    };
    let name = format!("{COPY}.{ending}");
    std::fs::create_dir_all(&images).map_err(io("directory creation"))?;
    write_atomic(&images.join(&name), bytes)?;
    // An earlier copy of another kind, which nothing names any more.
    for (other, ..) in KINDS.iter().filter(|(other, ..)| other != ending) {
        let _none = std::fs::remove_file(images.join(format!("{COPY}.{other}")));
    }
    *value = name.into();
    Ok(())
}
