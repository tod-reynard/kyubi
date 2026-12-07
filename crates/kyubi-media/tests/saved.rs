// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi_core::attachment::saved_name` (component 17 of
//! verification.md, AT-18 and AT-19), kept here because the verified core
//! holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! The rule the answers are compared with is written apart from the core's,
//! from privacy-and-security.md (Saved files and data directories), with
//! the standard library's own string functions.

use kyubi_core::attachment::{MimeKey, Sniffed, Stem, saved_name};

/// The allow-list of sniffed types and their extensions, as
/// privacy-and-security.md lists them.
const EXTENSIONS: [(MimeKey, &str); 17] = [
    (MimeKey::Jpeg, "jpg"),
    (MimeKey::Png, "png"),
    (MimeKey::Gif, "gif"),
    (MimeKey::Webp, "webp"),
    (MimeKey::Heic, "heic"),
    (MimeKey::Avif, "avif"),
    (MimeKey::Mp4, "mp4"),
    (MimeKey::Webm, "webm"),
    (MimeKey::QuickTime, "mov"),
    (MimeKey::Ogg, "ogg"),
    (MimeKey::Mp3, "mp3"),
    (MimeKey::M4a, "m4a"),
    (MimeKey::Flac, "flac"),
    (MimeKey::Wav, "wav"),
    (MimeKey::Pdf, "pdf"),
    (MimeKey::Zip, "zip"),
    (MimeKey::Text, "txt"),
];

/// The extensions of the files the shell interprets, as the design names
/// them.
const INTERPRETED: [&str; 6] = [
    "lnk",
    "url",
    "library-ms",
    "searchconnector-ms",
    "scf",
    "desktop",
];

/// Whether the shell would interpret a file of this name: the name, without
/// the dots and spaces Windows drops from its end, ends in one of the
/// extensions, in any ASCII case.
fn interpreted(name: &str) -> bool {
    let trimmed = name.trim_end_matches(['.', ' ']).to_ascii_lowercase();
    INTERPRETED
        .iter()
        .any(|extension| trimmed.ends_with(&format!(".{extension}")))
}

/// Names a sender might offer: plain ones, ones the shell interprets in
/// several spellings, ones that hide an interpreted extension behind dots
/// and spaces or put it before another, and blank ones.
fn offered_names() -> Vec<String> {
    let mut names: Vec<String> = [
        "photo.jpg",
        "photo.JPG",
        "photo.jpeg",
        "photo",
        "report.final.pdf",
        "archive.tar.gz",
        "notes.txt",
        "Bildschirmfoto 2026-11-28 um 14.30.12.png",
        "résumé.docx",
        "setup.exe",
        "x",
        ".hidden",
        "trailing.",
        "trailing ",
        "",
        ".",
        " ",
        ". . .",
        "lnk",
        "notalnk",
        "a.lnk.txt",
        "a.txt.lnk",
        "photo.jpg.lnk",
    ]
    .iter()
    .map(|name| (*name).to_owned())
    .collect();
    for extension in INTERPRETED {
        for stem in ["shortcut", "photo.jpg", ""] {
            let lower = format!("{stem}.{extension}");
            let upper = format!("{stem}.{}", extension.to_ascii_uppercase());
            let mut mixed = format!("{stem}.");
            for (place, letter) in extension.chars().enumerate() {
                mixed.push(if place % 2 == 0 {
                    letter.to_ascii_uppercase()
                } else {
                    letter
                });
            }
            for name in [lower, upper, mixed] {
                for tail in ["", ".", " ", "..", ". .", " . "] {
                    names.push(format!("{name}{tail}"));
                }
            }
        }
    }
    names
}

/// AT-18 and AT-19: for every sniffed type and every offered name, the
/// saved name is the one the rule gives, and no saved name is one the shell
/// interprets.
#[test]
fn at18_at19_the_saved_name_takes_its_extension_from_the_sniffed_type() {
    let names = offered_names();
    let mut sniffed_types: Vec<(Option<MimeKey>, Option<&str>)> = EXTENSIONS
        .iter()
        .map(|(mime, extension)| (Some(*mime), Some(*extension)))
        .collect();
    sniffed_types.push((None, None));
    let mut appended_bin = 0_u32;
    for (mime, extension) in sniffed_types {
        for stem in [Stem::Image, Stem::File] {
            let sniffed = Sniffed { stem, mime };
            for offered in &names {
                let saved = saved_name(sniffed, offered);
                // The rule, written apart.
                let blank = offered.trim_end_matches(['.', ' ']).is_empty();
                let expected = if blank {
                    let stem_text = match stem {
                        Stem::Image => "image",
                        _ => "file",
                    };
                    match extension {
                        Some(extension) => format!("{stem_text}.{extension}"),
                        None => "file.bin".to_owned(),
                    }
                } else if let Some(extension) = extension {
                    let dotted = format!(".{extension}");
                    if offered.to_ascii_lowercase().ends_with(&dotted) {
                        offered.clone()
                    } else {
                        format!("{offered}{dotted}")
                    }
                } else if interpreted(offered) {
                    appended_bin += 1;
                    format!("{offered}.bin")
                } else {
                    offered.clone()
                };
                assert_eq!(saved, expected, "{offered:?}");
                // AT-19, of the answer itself.
                assert!(!interpreted(&saved), "{saved:?}");
                assert_ne!(saved, "");
                if let Some(extension) = extension {
                    assert!(
                        saved
                            .to_ascii_lowercase()
                            .ends_with(&format!(".{extension}"))
                    );
                }
            }
        }
    }
    assert!(appended_bin > 0);
}

/// AT-18 and AT-19: the design's cases, one each.
#[test]
fn at19_the_designs_cases() {
    let unknown = Sniffed {
        stem: Stem::File,
        mime: None,
    };
    for name in [
        "invoice.lnk",
        "invoice.url",
        "x.library-ms",
        "x.searchConnector-ms",
        "x.scf",
        "x.desktop",
    ] {
        assert_eq!(saved_name(unknown, name), format!("{name}.bin"));
    }
    // Windows drops the dots and spaces a name ends in.
    assert_eq!(saved_name(unknown, "invoice.lnk. "), "invoice.lnk. .bin");
    // Any other name of a type without an entry is offered as it is.
    assert_eq!(saved_name(unknown, "setup.exe"), "setup.exe");
    assert_eq!(saved_name(unknown, "report.docx"), "report.docx");
    // A type on the allow-list gives its own extension, whatever was
    // offered.
    let jpeg = Sniffed {
        stem: Stem::Image,
        mime: Some(MimeKey::Jpeg),
    };
    assert_eq!(saved_name(jpeg, "photo.jpg"), "photo.jpg");
    assert_eq!(saved_name(jpeg, "photo.JPG"), "photo.JPG");
    assert_eq!(saved_name(jpeg, "photo.png"), "photo.png.jpg");
    assert_eq!(saved_name(jpeg, "invoice.lnk"), "invoice.lnk.jpg");
    assert_eq!(saved_name(jpeg, ""), "image.jpg");
    assert_eq!(saved_name(unknown, ""), "file.bin");
}
