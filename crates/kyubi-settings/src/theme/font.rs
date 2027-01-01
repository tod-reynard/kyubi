// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fonts a theme brings (D1006): the folders of its own that hold them,
//! and the bytes of one. Nothing here looks into a font: it may come from a
//! stranger, and only the locked-down process does (D841, D1005).

use std::io::Read as _;
use std::path::{Path, PathBuf};

use kyubi_core::decoding::MOST_TO_CLEAN_BYTES;
use kyubi_core::theme_fonts::{MOST_FONT_BYTES, one_font};
use sha2::{Digest as _, Sha256};

use super::is_plain_name;
use crate::here::leads_away;

/// The directory of a theme's fonts, beside its file. Each is a folder in it.
pub const FONTS_DIR: &str = "fonts";

/// The most fonts of one theme that are looked at.
const MAX_FONTS: usize = 64;
/// The most entries of a font's folder that are looked at.
const MAX_ENTRIES: usize = 256;
/// What the files of a font end in.
const ENDINGS: [&str; 4] = ["ttf", "otf", "woff", "woff2"];

/// A font that a theme brings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeFont {
    /// What the theme and the settings call it: the name of its folder.
    pub name: String,
    /// The folder.
    pub folder: PathBuf,
}

/// The fonts of the theme in `dir`, by name. One whose folder has no plain
/// name, or is a link out of the theme, is passed over.
pub(super) fn fonts(dir: &Path) -> Vec<ThemeFont> {
    let (Ok(entries), Ok(inside)) = (std::fs::read_dir(dir.join(FONTS_DIR)), dir.canonicalize())
    else {
        return Vec::new();
    };
    let mut fonts: Vec<ThemeFont> = entries
        .filter_map(|entry| {
            let folder = entry.ok()?.path();
            let name = folder.file_name()?.to_str()?.to_owned();
            let real = folder.canonicalize().ok()?;
            let of_theme = real.starts_with(&inside) && real.is_dir();
            (is_plain_name(&name) && of_theme).then_some(ThemeFont { name, folder })
        })
        .take(MAX_FONTS)
        .collect();
    fonts.sort_by(|a, b| a.name.cmp(&b.name));
    fonts
}

/// The files of one font, as they were read.
pub struct FontFiles {
    /// What the user's answer is kept under (D1006): the SHA-256 of the
    /// sorted SHA-256 digests of the files, in hexadecimal digits.
    pub digest: String,
    /// The files' bytes.
    pub files: Vec<Vec<u8>>,
}

impl std::fmt::Debug for FontFiles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontFiles")
            .field("files", &self.files.len())
            .finish_non_exhaustive()
    }
}

/// Reads the font in `folder`, one of a theme of the user whose settings are
/// in `config`.
///
/// # Errors
///
/// The files cannot be read, or are no one font by the core's limits
/// (FT-1); the text says which.
pub fn read_font(folder: &Path, config: &Path) -> Result<FontFiles, &'static str> {
    const UNREAD: &str = "its files cannot be read";
    const ELSEWHERE: &str = "one of its files is not on a drive of this computer";
    const NOT_ONE: &str =
        "its folder wants 1 to 16 font files of at most 32 MiB, and 64 MiB together";
    if leads_away(folder, config) {
        return Err(ELSEWHERE);
    }
    let inside = folder.canonicalize().map_err(|_gone| UNREAD)?;
    let entries = std::fs::read_dir(folder).map_err(|_gone| UNREAD)?;
    let mut paths = Vec::new();
    let mut sizes = Vec::new();
    for entry in entries.take(MAX_ENTRIES) {
        let path = entry.map_err(|_gone| UNREAD)?.path();
        let ending = path.extension().and_then(|ending| ending.to_str());
        if !ending.is_some_and(|e| ENDINGS.iter().any(|known| known.eq_ignore_ascii_case(e))) {
            continue;
        }
        if leads_away(&path, config) {
            return Err(ELSEWHERE);
        }
        // Asked before it is opened, since opening a pipe may wait for good.
        let real = path.canonicalize().map_err(|_gone| UNREAD)?;
        let facts = std::fs::metadata(&real).map_err(|_gone| UNREAD)?;
        if !real.starts_with(&inside) || !facts.is_file() {
            return Err("one of its files is no file of the theme");
        }
        sizes.push(facts.len());
        paths.push(real);
    }
    if !one_font(&sizes) {
        return Err(NOT_ONE);
    }
    let mut files = Vec::with_capacity(paths.len());
    // They may have grown since they were listed, so no more is read than
    // tells that.
    let mut left = MOST_FONT_BYTES;
    for path in paths {
        let most = MOST_TO_CLEAN_BYTES.min(left) + 1;
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .and_then(|file| file.take(most).read_to_end(&mut bytes))
            .map_err(|_failed| UNREAD)?;
        left = left.saturating_sub(bytes.len() as u64);
        files.push(bytes);
    }
    let read: Vec<u64> = files.iter().map(|bytes| bytes.len() as u64).collect();
    if !one_font(&read) {
        return Err(NOT_ONE);
    }
    Ok(FontFiles {
        digest: digest(&files),
        files,
    })
}

fn digest(files: &[Vec<u8>]) -> String {
    let mut each: Vec<[u8; 32]> = files
        .iter()
        .map(|bytes| Sha256::digest(bytes).into())
        .collect();
    each.sort_unstable();
    let all: [u8; 32] = Sha256::digest(each.concat()).into();
    all.iter()
        .flat_map(|byte| [byte >> 4, byte & 15])
        .filter_map(|digit| char::from_digit(digit.into(), 16))
        .collect()
}
