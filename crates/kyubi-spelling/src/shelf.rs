// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which dictionaries there are, and reading one (D1383).

use std::collections::BTreeSet;
use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use brotli_decompressor::Decompressor;
use encoding_rs::{Encoding, UTF_8, WINDOWS_1252};

use crate::Dictionary;

/// The dictionaries that ship with kyubi, made by
/// `scripts/build-dictionaries.py`, whose order this is: a language without
/// a country means its first.
macro_rules! bundled {
    ($($tag:literal),+ $(,)?) => {
        &[$((
            $tag,
            include_bytes!(concat!("../assets/", $tag, ".aff.br")),
            include_bytes!(concat!("../assets/", $tag, ".dic.br")),
        )),+]
    };
}

/// A dictionary's tag and its two files, compressed.
type Bundled = (&'static str, &'static [u8], &'static [u8]);

const BUNDLED: &[Bundled] = bundled![
    "en-US", "en-GB", "en-AU", "en-CA", "de-DE", "de-AT", "de-CH", "fr-FR", "es-ES", "pt-BR",
    "pt-PT", "it-IT", "nl-NL", "pl-PL", "ru-RU", "sv-SE",
];

/// Where the packages of a Linux system put theirs.
#[cfg(target_os = "linux")]
const SYSTEM: &[&str] = &["/usr/share/hunspell", "/usr/share/myspell"];
#[cfg(not(target_os = "linux"))]
const SYSTEM: &[&str] = &[];

/// The longest file that is read. The longest known, Hungarian's list of
/// words, is a tenth of it.
const LONGEST_FILE: u64 = 64 * 1024 * 1024;

/// Why a dictionary can't be used. Says nothing of what is in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotLoaded {
    /// One of the two files can't be read, or is too long.
    #[error("the dictionary's files can't be read")]
    Unreadable,
    /// The files are in an encoding that isn't known.
    #[error("the dictionary is in an unknown encoding")]
    Encoding,
    /// The files aren't a dictionary, or one of a kind that isn't understood.
    #[error("the dictionary isn't understood")]
    Format,
    /// The library failed over it.
    #[error("the dictionary can't be used")]
    Broken,
}

impl NotLoaded {
    /// The reason as one word for a log.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Unreadable => "unreadable",
            Self::Encoding => "encoding",
            Self::Format => "format",
            Self::Broken => "broken",
        }
    }
}

/// Where one dictionary is.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Place {
    /// In the program.
    Bundled(usize),
    /// Two files, by their path without the ending.
    Files(PathBuf),
}

/// The dictionaries that can be used, in the order in which they are
/// preferred: the user's own, those that ship with kyubi, the system's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shelf {
    tags: Vec<Vec<u8>>,
    places: Vec<Place>,
}

impl Shelf {
    /// Looks which there are. The user's own are in `own`. Reads the names of
    /// files and none of the files.
    #[must_use]
    pub fn new(own: Option<&Path>) -> Self {
        Self::with(own, SYSTEM.iter().map(Path::new))
    }

    fn with<'a>(own: Option<&Path>, system: impl Iterator<Item = &'a Path>) -> Self {
        let bundled = BUNDLED
            .iter()
            .enumerate()
            .map(|(at, (tag, _, _))| ((*tag).to_owned(), Place::Bundled(at)));
        let all: Vec<(String, Place)> = own
            .into_iter()
            .flat_map(in_folder)
            .chain(bundled)
            .chain(system.flat_map(in_folder))
            .collect();
        let (tags, places) = all
            .into_iter()
            .map(|(tag, place)| (tag.into_bytes(), place))
            .unzip();
        Self { tags, places }
    }

    /// The language tag of each, as `kyubi_core::spelling::chosen` takes
    /// them, whose answer is a place in this list.
    #[must_use]
    pub fn tags(&self) -> &[Vec<u8>] {
        &self.tags
    }

    /// Reads the one at place `at`, off the interface's thread.
    ///
    /// # Errors
    ///
    /// If its files can't be read or understood.
    pub fn load(&self, at: usize) -> Result<Dictionary, NotLoaded> {
        let (affixes, words) = match self.places.get(at).ok_or(NotLoaded::Unreadable)? {
            Place::Bundled(at) => {
                let (_, affixes, words) = BUNDLED.get(*at).ok_or(NotLoaded::Unreadable)?;
                (unpacked(affixes)?, unpacked(words)?)
            }
            Place::Files(stem) => from_files(stem)?,
        };
        Dictionary::parse(&affixes, &words)
    }
}

/// The dictionaries in `folder`: the names of its `.dic` files that have an
/// `.aff` file beside them, in their order. The `hyph_` files that stand
/// beside them on many systems say where words are divided.
fn in_folder(folder: &Path) -> Vec<(String, Place)> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let stems: BTreeSet<PathBuf> = entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|ending| ending == "dic"))
        .map(|path| path.with_extension(""))
        .filter(|stem| with_ending(stem, "aff").is_file())
        .collect();
    stems
        .into_iter()
        .filter_map(|stem| Some((stem.file_name()?.to_str()?.to_owned(), Place::Files(stem))))
        .filter(|(tag, _)| !tag.starts_with("hyph"))
        .collect()
}

/// `stem` with `.` and `ending` behind it, also where a `.` is in its name.
fn with_ending(stem: &Path, ending: &str) -> PathBuf {
    let mut name = stem.as_os_str().to_owned();
    name.push(".");
    name.push(ending);
    PathBuf::from(name)
}

fn unpacked(small: &[u8]) -> Result<String, NotLoaded> {
    let mut text = String::new();
    Decompressor::new(small, 64 * 1024)
        .read_to_string(&mut text)
        .map_err(|_broken| NotLoaded::Unreadable)?;
    Ok(text)
}

/// The two files of a dictionary as text, by what its `SET` line says.
///
/// Without a `FLAG` line a flag is one byte, whatever the encoding, and
/// spellbook takes the first byte of the letter that it became. So each such
/// byte becomes one letter here, and a `FLAG` line says that a flag is that.
fn from_files(stem: &Path) -> Result<(String, String), NotLoaded> {
    let affixes = whole_file(&with_ending(stem, "aff"))?;
    let words = whole_file(&with_ending(stem, "dic"))?;
    let encoding = encoding_of(&affixes)?;
    let text = |bytes: &[u8]| encoding.decode(bytes).0.into_owned();
    if lines_of(&affixes).any(|line| line.starts_with(b"FLAG")) {
        return Ok((text(&affixes), text(&words)));
    }
    let (affixes, words) = if encoding == UTF_8 {
        let affixes = lines_of(&affixes).map(affix_line);
        let words = lines_of(&words).map(|line| with_flags_behind(line, b'/'));
        (affixes.collect(), words.collect::<Vec<_>>().join("\n"))
    } else {
        (vec![text(&affixes)], text(&words))
    };
    Ok((format!("FLAG UTF-8\n{}", affixes.join("\n")), words))
}

/// The lines of a file, without the mark that one in UTF-8 may start with.
fn lines_of(file: &[u8]) -> impl Iterator<Item = &[u8]> {
    let file = file.strip_prefix(b"\xef\xbb\xbf").unwrap_or(file);
    file.split(|byte| *byte == b'\n')
}

/// A line of an affix file in UTF-8 whose flags are bytes. Those with more
/// than one flag, or with text beside them, are known by their name.
fn affix_line(line: &[u8]) -> String {
    let mut parts: Vec<&[u8]> = line.split(u8::is_ascii_whitespace).collect();
    parts.retain(|part| !part.is_empty());
    match parts.as_slice() {
        [name @ (b"PFX" | b"SFX"), flag, rest @ ..] => {
            let rest = rest.iter().map(|part| with_flags_behind(part, b'/'));
            let start = [as_text(name), flags(flag)].into_iter();
            start.chain(rest).collect::<Vec<_>>().join(" ")
        }
        [b"AF", all] => format!("AF {}", flags(all)),
        [name, flag] if std::str::from_utf8(flag).is_err() => {
            format!("{} {}", as_text(name), flags(flag))
        }
        _ => as_text(line),
    }
}

/// `line` with what stands behind `mark`, up to a space, taken for flags.
fn with_flags_behind(line: &[u8], mark: u8) -> String {
    let Some(at) = line.iter().position(|byte| *byte == mark) else {
        return as_text(line);
    };
    let (word, behind) = line.split_at(at + 1);
    let end = behind.iter().position(u8::is_ascii_whitespace);
    let (all, rest) = behind.split_at(end.unwrap_or(behind.len()));
    format!("{}{}{}", as_text(word), flags(all), as_text(rest))
}

fn as_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Flags of one byte each as one letter each: those past ASCII as letters for
/// private use, since some of Latin-1's are spaces.
fn flags(bytes: &[u8]) -> String {
    let letter = |byte: &u8| match *byte {
        plain @ 0..0x80 => char::from(plain),
        other => char::from_u32(0xe000 + u32::from(other)).unwrap_or(char::REPLACEMENT_CHARACTER),
    };
    bytes.iter().map(letter).collect()
}

fn whole_file(path: &Path) -> Result<Vec<u8>, NotLoaded> {
    let unreadable = |_| NotLoaded::Unreadable;
    // Looked at before it is opened: opening a pipe waits for its other end.
    if !std::fs::metadata(path).map_err(unreadable)?.is_file() {
        return Err(NotLoaded::Unreadable);
    }
    let mut bytes = Vec::new();
    let file = File::open(path).map_err(unreadable)?;
    let read = file.take(LONGEST_FILE + 1).read_to_end(&mut bytes);
    if u64::try_from(read.map_err(unreadable)?).is_ok_and(|length| length <= LONGEST_FILE) {
        Ok(bytes)
    } else {
        Err(NotLoaded::Unreadable)
    }
}

/// The encoding that `affixes` names, by Hunspell's names for them. Without a
/// `SET` line it is Latin-1, which Hunspell takes too.
fn encoding_of(affixes: &[u8]) -> Result<&'static Encoding, NotLoaded> {
    let Some(name) = affixes
        .split(|byte| *byte == b'\n')
        .map(|line| line.strip_prefix(b"\xef\xbb\xbf").unwrap_or(line))
        .find_map(|line| line.strip_prefix(b"SET"))
    else {
        return Ok(WINDOWS_1252);
    };
    let name = String::from_utf8_lossy(name).trim().to_ascii_lowercase();
    let label = match name.as_str() {
        "microsoft-cp1251" => "windows-1251".to_owned(),
        "tis620-2533" => "tis-620".to_owned(),
        _ => name.replace("iso8859", "iso-8859"),
    };
    Encoding::for_label(label.as_bytes()).ok_or(NotLoaded::Encoding)
}

/// The system's language as a BCP-47 tag, empty if it names none. Asks the
/// system alone.
#[must_use]
pub fn system_language() -> Vec<u8> {
    sys_locale::get_locale().unwrap_or_default().into_bytes()
}

#[cfg(test)]
#[path = "shelf_tests.rs"]
mod tests;
