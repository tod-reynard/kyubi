// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The independent test of the saved name's cleaning (component 17 of
//! verification.md, AT-26 to AT-29), written by neither Verus role
//! ([D77](../../../docs/architecture.md#decision-records)). The expected
//! values come from privacy-and-security.md (Saved files and data
//! directories), the owner's answer to Q162 (D80) and Microsoft's page on
//! naming files (the characters and names Windows refuses or takes as a
//! device); never from the specification's functions.
//!
//! The owner's answer fixes what is cleaned: seven more extensions the shell
//! interprets, path separators and control characters replaced,
//! bidirectional overrides and isolates removed, a reserved device name
//! changed so that it is no longer one, and the name cut to a length the
//! file systems allow, keeping its extension. Left out until
//! [Q296](../../../docs/open-questions.md#for-the-user) is answered, so no
//! case here asks for them: what a character is replaced by, the colon, the
//! embeddings U+202A to U+202C and the marks, how a device name is changed,
//! `COM0` and the superscript digits, a device name before a second
//! extension, and where a long name is cut. Names holding `< > " | ? *` are
//! not offered either: they stay for the save dialog to report.

use kyubi_core::attachment::{MimeKey, Sniffed, Stem, saved_name};

/// The extensions of the files the shell interprets: the design's six and
/// the seven the owner added (Q162).
const INTERPRETED: [&str; 13] = [
    "lnk",
    "url",
    "library-ms",
    "searchconnector-ms",
    "scf",
    "desktop",
    "pif",
    "website",
    "theme",
    "search-ms",
    "appref-ms",
    "webloc",
    "inetloc",
];

/// The seven extensions the owner added.
const ADDED: [&str; 7] = [
    "pif",
    "website",
    "theme",
    "search-ms",
    "appref-ms",
    "webloc",
    "inetloc",
];

/// The names Windows reserves for devices, as Microsoft's naming page lists
/// them, without `COM0`, `LPT0` and the superscript digits (Q296).
fn devices() -> Vec<String> {
    let mut names: Vec<String> = ["CON", "PRN", "AUX", "NUL"]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    for digit in 1..=9 {
        names.push(format!("COM{digit}"));
        names.push(format!("LPT{digit}"));
    }
    names
}

/// The bidirectional overrides (U+202D, U+202E) and isolates (U+2066 to
/// U+2069) the owner's answer has removed.
const BIDI: [char; 6] = [
    '\u{202D}', '\u{202E}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
];

const UNKNOWN: Sniffed = Sniffed {
    stem: Stem::File,
    mime: None,
};
const TEXT: Sniffed = Sniffed {
    stem: Stem::File,
    mime: Some(MimeKey::Text),
};
const JPEG: Sniffed = Sniffed {
    stem: Stem::Image,
    mime: Some(MimeKey::Jpeg),
};

/// Whether the shell would interpret a file of this name: the name, without
/// the dots and spaces Windows drops from its end, ends in one of the
/// extensions, in any ASCII case.
fn interpreted(name: &str) -> bool {
    let trimmed = name.trim_end_matches(['.', ' ']).to_ascii_lowercase();
    INTERPRETED
        .iter()
        .any(|extension| trimmed.ends_with(&format!(".{extension}")))
}

/// Whether a name is a device to Windows: its part before the first full
/// stop is a reserved name, in any case.
fn device(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    devices().contains(&base)
}

/// What every answer holds of itself: not blank, not interpreted, no path
/// separator, control character, override or isolate, no device name, and
/// at most 255 bytes.
fn check_answer(offered: &str, saved: &str) {
    let case = format!("{offered:?} saved as {saved:?}");
    assert!(!saved.trim_end_matches(['.', ' ']).is_empty(), "{case}");
    assert!(!interpreted(saved), "{case}");
    assert!(!saved.contains(['/', '\\']), "{case}");
    assert!(!saved.chars().any(char::is_control), "{case}");
    assert!(!saved.contains(BIDI), "{case}");
    assert!(!device(saved), "{case}");
    assert!(saved.len() <= 255, "{case}");
}

/// Whether `part` holds the characters of `whole` that are not in `left
/// out`, in order: nothing else of the offered name was taken away.
fn keeps_the_rest(whole: &str, saved: &str, left_out: impl Fn(char) -> bool) -> bool {
    let mut saved = saved.chars();
    whole
        .chars()
        .filter(|c| !left_out(*c))
        .all(|wanted| saved.any(|c| c == wanted))
}

/// The offered names of the cases below, under the types they are offered
/// with: each case's own names, for the files made on Windows.
#[cfg(windows)]
fn every_case() -> Vec<(Sniffed, String)> {
    let mut cases = Vec::new();
    for name in added_extension_names() {
        cases.push((UNKNOWN, name.clone()));
        cases.push((TEXT, name));
    }
    for name in separated_names() {
        for sniffed in [UNKNOWN, TEXT, JPEG] {
            cases.push((sniffed, name.clone()));
        }
    }
    for name in bidi_names() {
        for sniffed in [UNKNOWN, TEXT] {
            cases.push((sniffed, name.clone()));
        }
    }
    cases.extend(device_cases());
    for name in long_names() {
        for sniffed in [UNKNOWN, TEXT, JPEG] {
            cases.push((sniffed, name.clone()));
        }
    }
    cases
}

/// Each added extension behind a stem, in three spellings, with the dots and
/// spaces Windows drops after it.
fn added_extension_names() -> Vec<String> {
    let mut names = Vec::new();
    for extension in ADDED {
        for stem in ["shortcut", "photo.jpg", ""] {
            let mut mixed = format!("{stem}.");
            for (place, letter) in extension.chars().enumerate() {
                mixed.push(if place % 2 == 0 {
                    letter.to_ascii_uppercase()
                } else {
                    letter
                });
            }
            let spellings = [
                format!("{stem}.{extension}"),
                format!("{stem}.{}", extension.to_ascii_uppercase()),
                mixed,
            ];
            for name in spellings {
                for tail in ["", ".", " ", ". ."] {
                    names.push(format!("{name}{tail}"));
                }
            }
        }
    }
    names
}

/// AT-26: the seven extensions the owner added are interpreted as the
/// design's six are. A type without an entry gets `.bin` appended, and a
/// type on the allow-list its own extension.
#[test]
fn at26_the_seven_added_extensions_are_interpreted() {
    let names = added_extension_names();
    assert_eq!(names.len(), 7 * 3 * 3 * 4);
    for offered in &names {
        let saved = saved_name(UNKNOWN, offered);
        assert_eq!(saved, format!("{offered}.bin"));
        check_answer(offered, &saved);
        let saved = saved_name(TEXT, offered);
        assert_eq!(saved, format!("{offered}.txt"));
        check_answer(offered, &saved);
    }
    // The design's own case, one per added extension.
    for extension in ADDED {
        let offered = format!("invoice.{extension}");
        assert_eq!(saved_name(UNKNOWN, &offered), format!("{offered}.bin"));
    }
}

/// The separators and control characters offered: both separators, every
/// C0 control character, DEL and the C1 controls.
fn replaced_characters() -> Vec<char> {
    let mut characters = vec!['/', '\\'];
    characters.extend((0_u8..=0x1F).map(char::from));
    characters.push('\u{7F}');
    characters.extend((0x80_u8..=0x9F).map(char::from));
    characters
}

/// Names with a separator or a control character inside, at the start and
/// before the extension, and paths a sender might offer.
fn separated_names() -> Vec<String> {
    let mut names = Vec::new();
    for c in replaced_characters() {
        names.push(format!("a{c}b.txt"));
        names.push(format!("{c}report.txt"));
        names.push(format!("report{c}.txt"));
        names.push(format!("x.lnk{c}y"));
    }
    for path in [
        "../../secret.txt",
        "..\\..\\Windows\\win.ini",
        "/home/someone/.profile",
        "\\\\server\\share\\invoice.lnk",
        "folder/invoice.url",
        "a\nb\r\tc.txt",
        "line\u{0}break.txt",
    ] {
        names.push(path.to_owned());
    }
    names
}

/// AT-27: a separator or a control character never reaches the answer, and
/// nothing else of the offered name is taken away. A replacement is made,
/// not a removal: the answer is no shorter in characters than the name with
/// the characters taken out. What the replacement is, is Q296's.
#[test]
fn at27_separators_and_control_characters_are_replaced() {
    let replaced = replaced_characters();
    let left_out = |c: char| replaced.contains(&c);
    for offered in separated_names() {
        for sniffed in [UNKNOWN, TEXT, JPEG] {
            let saved = saved_name(sniffed, &offered);
            check_answer(&offered, &saved);
            assert!(
                keeps_the_rest(&offered, &saved, left_out),
                "{offered:?} saved as {saved:?}"
            );
            assert!(
                saved.chars().count() >= offered.chars().count(),
                "{offered:?} saved as {saved:?}: replaced, not removed"
            );
            let ending = match sniffed.mime {
                Some(MimeKey::Text) => Some(".txt"),
                Some(MimeKey::Jpeg) => Some(".jpg"),
                _ => None,
            };
            if let Some(ending) = ending {
                assert!(saved.to_ascii_lowercase().ends_with(ending), "{saved:?}");
            }
        }
    }
}

/// Names with an override or an isolate: one that turns an extension
/// around, one inside an interpreted extension, and one alone at the start.
fn bidi_names() -> Vec<String> {
    let mut names = Vec::new();
    for b in BIDI {
        names.push(format!("invoice{b}gpj.exe"));
        names.push(format!("x.l{b}nk"));
        names.push(format!("{b}report.txt"));
        names.push(format!("photo{b}{b}.txt"));
    }
    names
}

/// AT-27: overrides and isolates are removed, and nothing else changes in a
/// name that needs nothing else, so these answers are exact. A name in
/// which the removal uncovers an extension the shell interprets is not
/// saved as one.
#[test]
fn at27_overrides_and_isolates_are_removed() {
    for b in BIDI {
        let offered = format!("invoice{b}gpj.exe");
        assert_eq!(saved_name(UNKNOWN, &offered), "invoicegpj.exe");
        assert_eq!(saved_name(TEXT, &offered), "invoicegpj.exe.txt");
        let offered = format!("{b}report.txt");
        assert_eq!(saved_name(UNKNOWN, &offered), "report.txt");
        assert_eq!(saved_name(TEXT, &offered), "report.txt");
        let offered = format!("photo{b}{b}.txt");
        assert_eq!(saved_name(TEXT, &offered), "photo.txt");
    }
    for offered in bidi_names() {
        for sniffed in [UNKNOWN, TEXT] {
            let saved = saved_name(sniffed, &offered);
            check_answer(&offered, &saved);
            assert!(keeps_the_rest(&offered, &saved, |c| BIDI.contains(&c)));
        }
    }
}

/// Each device name in three spellings, bare and with one extension, under
/// types that leave the answer one extension: the bare name under every
/// type, `.txt` under a type without an entry and text, `.jpg` under one
/// without an entry and JPEG. A device name before a second extension is
/// Q296's.
fn device_cases() -> Vec<(Sniffed, String)> {
    let mut cases = Vec::new();
    for name in devices() {
        let lower = name.to_ascii_lowercase();
        let mut mixed = String::new();
        for (place, letter) in name.chars().enumerate() {
            mixed.push(if place % 2 == 0 {
                letter
            } else {
                letter.to_ascii_lowercase()
            });
        }
        for spelling in [name.clone(), lower, mixed] {
            for sniffed in [UNKNOWN, TEXT, JPEG] {
                cases.push((sniffed, spelling.clone()));
            }
            for sniffed in [UNKNOWN, TEXT] {
                cases.push((sniffed, format!("{spelling}.txt")));
            }
            for sniffed in [UNKNOWN, JPEG] {
                cases.push((sniffed, format!("{spelling}.jpg")));
            }
        }
    }
    cases
}

/// AT-28: no answer is a device name, under a type without an entry and
/// under one whose extension is appended. Names that are no device on
/// Microsoft's list are left as they are.
#[test]
fn at28_reserved_device_names_are_changed() {
    let cases = device_cases();
    assert_eq!(cases.len(), 22 * 3 * 7);
    for (sniffed, offered) in &cases {
        let saved = saved_name(*sniffed, offered);
        check_answer(offered, &saved);
        let wanted = match sniffed.mime {
            Some(MimeKey::Text) => ".txt",
            Some(MimeKey::Jpeg) => ".jpg",
            _ => "",
        };
        assert!(saved.to_ascii_lowercase().ends_with(wanted), "{saved:?}");
    }
    for offered in [
        "CONFIG.txt",
        "NULL.txt",
        "console.txt",
        "COM10.txt",
        "LPT10.txt",
        "xCON.txt",
        "my nul.txt",
        "report.con.txt",
    ] {
        assert_eq!(saved_name(TEXT, offered), offered);
        assert_eq!(saved_name(UNKNOWN, offered), offered);
    }
}

/// Names of 239 to 300 bytes of UTF-8 that end in `.txt`, their stems made
/// of one-, two- and four-byte characters, padded at the start so that a
/// character's bytes fall across every place a cut could be.
fn long_names() -> Vec<String> {
    let mut names = Vec::new();
    for filler in ['a', '\u{E9}', '\u{1F600}'] {
        for length in 239..=300 {
            let stem_bytes = length - ".txt".len();
            let padding = stem_bytes % filler.len_utf8();
            let mut name = "p".repeat(padding);
            while name.len() < stem_bytes {
                name.push(filler);
            }
            name.push_str(".txt");
            assert_eq!(name.len(), length);
            names.push(name);
        }
    }
    names
}

/// AT-29: no answer has more than 255 bytes, the most the file systems
/// allow, and a cut keeps the extension and takes from the end of the stem
/// alone. Where the cut falls is Q296's, so only that it is a cut is
/// checked.
#[test]
fn at29_long_names_are_cut_keeping_their_extension() {
    let mut cut = 0_u32;
    for offered in long_names() {
        let stem = offered.strip_suffix(".txt").expect("a .txt name");
        for sniffed in [UNKNOWN, TEXT] {
            let saved = saved_name(sniffed, &offered);
            check_answer(&offered, &saved);
            let kept = saved
                .strip_suffix(".txt")
                .unwrap_or_else(|| panic!("{saved:?} keeps .txt"));
            assert!(!kept.is_empty(), "{saved:?}");
            assert!(stem.starts_with(kept), "{offered:?} saved as {saved:?}");
            if offered.len() > 255 {
                assert!(kept.len() < stem.len());
            }
            if kept.len() < stem.len() {
                cut += 1;
            }
        }
        let saved = saved_name(JPEG, &offered);
        check_answer(&offered, &saved);
        let extension = std::path::Path::new(&saved).extension();
        assert!(
            extension.is_some_and(|e| e.eq_ignore_ascii_case("jpg")),
            "{saved:?}"
        );
    }
    assert!(cut > 0);
}

/// Every answer of the cases above made as a file in a folder of its own,
/// on Windows: each is created as a file of exactly that name, and none
/// opens a device, escapes the folder or fails.
#[cfg(windows)]
#[test]
fn at27_at28_at29_each_answer_is_a_file_on_windows() {
    let root = std::env::temp_dir().join(format!("kyubi-media-cleaned-{}", std::process::id()));
    if root.exists() {
        std::fs::remove_dir_all(&root).expect("an old folder is removed");
    }
    let cases = every_case();
    assert!(cases.len() > 1000, "{}", cases.len());
    for (place, (sniffed, offered)) in cases.iter().enumerate() {
        let saved = saved_name(*sniffed, offered);
        // Windows drops the dots and spaces a name ends in; such an answer
        // is still a file, under the shorter name.
        let on_disk = saved.trim_end_matches(['.', ' ']);
        let folder = root.join(format!("{place}"));
        std::fs::create_dir_all(&folder).expect("the folder is made");
        std::fs::write(folder.join(&saved), b"x")
            .unwrap_or_else(|e| panic!("{offered:?} saved as {saved:?}: {e}"));
        let entries: Vec<_> = std::fs::read_dir(&folder)
            .expect("the folder is read")
            .map(|entry| entry.expect("an entry"))
            .collect();
        assert_eq!(entries.len(), 1, "{offered:?} saved as {saved:?}");
        let entry = &entries[0];
        assert_eq!(
            entry.file_name().to_str(),
            Some(on_disk),
            "{offered:?} saved as {saved:?}"
        );
        assert!(entry.file_type().expect("its type").is_file(), "{saved:?}");
    }
    std::fs::remove_dir_all(&root).expect("the folder is removed");
}
