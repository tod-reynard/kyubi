// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which dictionaries are found, in which order, and what a file that is
//! none gives.

use std::fs;

use super::*;

/// An empty folder that goes with the test.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("kyubi-spelling-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _gone = fs::remove_dir_all(&self.0);
    }
}

const AFFIXES: &str = "SET UTF-8\nSFX S Y 1\nSFX S 0 s .\n";

fn tags(shelf: &Shelf) -> Vec<&str> {
    shelf
        .tags()
        .iter()
        .map(|tag| std::str::from_utf8(tag).unwrap())
        .collect()
}

/// The user's own stand before those that ship, and the system's behind
/// them. A file that says where words are divided is no dictionary, nor is a
/// list of words without its rules.
#[test]
fn the_users_own_come_first_and_the_systems_last() {
    let (own, system) = (Folder::new(), Folder::new());
    for (folder, name) in [
        (&own, "eo.aff"),
        (&own, "eo.dic"),
        (&own, "lonely.dic"),
        (&own, "notes.txt"),
        (&system, "hyph_fi.aff"),
        (&system, "hyph_fi.dic"),
        (&system, "fi_FI.aff"),
        (&system, "fi_FI.dic"),
    ] {
        fs::write(folder.path().join(name), "").unwrap();
    }
    let shelf = Shelf::with(Some(own.path()), [system.path()].into_iter());
    let tags = tags(&shelf);
    assert_eq!(tags.first(), Some(&"eo"));
    assert_eq!(tags.last(), Some(&"fi_FI"));
    assert_eq!(tags.len(), BUNDLED.len() + 2, "{tags:?}");
}

#[test]
fn a_folder_that_is_not_there_has_none() {
    let folder = Folder::new();
    let shelf = Shelf::with(Some(&folder.path().join("none")), std::iter::empty());
    assert_eq!(shelf.tags().len(), BUNDLED.len());
}

/// A dictionary in an old encoding reads as one in UTF-8 does.
#[test]
fn a_file_is_read_in_the_encoding_it_names() {
    let folder = Folder::new();
    let stem = folder.path().join("xx");
    for (set, word) in [
        ("SET UTF-8\n", "gr\u{fc}n".as_bytes()),
        ("\u{feff}SET UTF-8\n", "gr\u{fc}n".as_bytes()),
        ("SET ISO8859-1\n", b"gr\xfcn"),
        ("SET ISO8859-2\r\n", b"gr\xfcn"),
        ("", b"gr\xfcn"),
    ] {
        fs::write(with_ending(&stem, "aff"), set).unwrap();
        fs::write(with_ending(&stem, "dic"), [b"1\n", word, b"\n"].concat()).unwrap();
        let shelf = Shelf::with(Some(folder.path()), std::iter::empty());
        let heard = shelf.load(0).unwrap().hear("gr\u{fc}n").unwrap();
        assert!(heard.reads && heard.knows, "{set:?}");
    }
}

#[test]
fn what_is_no_dictionary_says_why() {
    let folder = Folder::new();
    let stem = folder.path().join("xx");
    let load = || Shelf::with(Some(folder.path()), std::iter::empty()).load(0);

    fs::write(with_ending(&stem, "aff"), "SET KLINGON-1\n").unwrap();
    fs::write(with_ending(&stem, "dic"), "1\nword\n").unwrap();
    assert_eq!(load().unwrap_err(), NotLoaded::Encoding);

    fs::write(with_ending(&stem, "aff"), AFFIXES).unwrap();
    fs::write(with_ending(&stem, "dic"), "no number\nword\n").unwrap();
    assert_eq!(load().unwrap_err(), NotLoaded::Format);

    fs::write(with_ending(&stem, "dic"), "1\nword/S\n").unwrap();
    assert!(load().unwrap().hear("words").unwrap().knows);

    let shelf = Shelf::with(Some(folder.path()), std::iter::empty());
    fs::remove_file(with_ending(&stem, "dic")).unwrap();
    assert_eq!(shelf.load(0).unwrap_err(), NotLoaded::Unreadable);
    assert_eq!(shelf.load(1000).unwrap_err(), NotLoaded::Unreadable);
}

#[test]
fn a_folder_in_a_files_place_is_unreadable() {
    let folder = Folder::new();
    let stem = folder.path().join("xx");
    fs::write(with_ending(&stem, "aff"), AFFIXES).unwrap();
    fs::create_dir(with_ending(&stem, "dic")).unwrap();
    let shelf = Shelf::with(Some(folder.path()), std::iter::empty());
    assert_eq!(shelf.load(0).unwrap_err(), NotLoaded::Unreadable);
}

/// Without a `FLAG` line a flag is a byte, in UTF-8 files too, as Hungary's
/// has them: no two are the same, and none is a space.
#[test]
fn a_flag_is_a_byte_where_no_line_says_otherwise() {
    let folder = Folder::new();
    let stem = folder.path().join("xx");
    for set in [
        &b"SET UTF-8"[..],
        b"SET ISO8859-1",
        b"\xef\xbb\xbfSET UTF-8",
    ] {
        let affixes = [
            set,
            b"\nFORBIDDENWORD \xe8\nSFX \xe9 Y 1\nSFX \xe9 0 s .\nSFX \xe1 Y 1\nSFX \xe1 0 t/\xe9 .\n",
        ]
        .concat();
        fs::write(with_ending(&stem, "aff"), affixes).unwrap();
        let words =
            b"4\nlamp/\xe9\nhand/\xe1\nfoot/\xa0\xe9 po:noun\nlamps/\xe8\nhead/\xa0\xc3\xa9\n";
        fs::write(with_ending(&stem, "dic"), words).unwrap();
        let dictionary = Shelf::with(Some(folder.path()), std::iter::empty())
            .load(0)
            .unwrap();
        let knows = |word| dictionary.hear(word).unwrap().knows;
        for (word, known) in [
            ("lamp", true),
            ("lamps", false),
            ("lampt", false),
            ("handt", true),
            ("handts", true),
            ("hands", false),
            ("foots", true),
            ("head", true),
        ] {
            assert_eq!(knows(word), known, "{word} in {set:?}");
        }
    }
}

/// The two rules that the library fails over (B1756), in files as small as
/// show it: a word joined from parts that count too many syllables, as in
/// Hungarian, and the letter that is written twice for three times.
#[test]
fn what_the_library_fails_over_is_left_out() {
    let folder = Folder::new();
    let stem = folder.path().join("xx");
    let syllables = "SET UTF-8\nCOMPOUNDMIN 1\nCOMPOUNDFLAG Y\nCOMPOUNDROOT y\n\
        COMPOUNDWORDMAX 2 y\nCOMPOUNDSYLLABLE 6 aei\nSFX S Y 1\nSFX S 0 el/Y .\n";
    let triple = "SET UTF-8\nCOMPOUNDMIN 1\nCOMPOUNDFLAG Y\nSIMPLIFIEDTRIPLE\n";
    for (affixes, words, word) in [
        (syllables, "2\nhajo/Yy\nuzer/YyS\n", "hajouzerel"),
        (triple, "2\na/Y\nba/Y\n", "baaqx"),
    ] {
        fs::write(with_ending(&stem, "aff"), affixes).unwrap();
        fs::write(with_ending(&stem, "dic"), words).unwrap();
        let dictionary = Shelf::with(Some(folder.path()), std::iter::empty())
            .load(0)
            .unwrap();
        assert!(dictionary.hear(word).is_ok(), "{word}");
    }
}
