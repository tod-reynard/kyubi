// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi_core::attachment::saved_name` (component 17 of
//! verification.md, AT-18, AT-19 and AT-33 to AT-41), kept here because the
//! verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! The rule the answers are compared with is written apart from the core's,
//! from privacy-and-security.md (Saved files and data directories), with
//! the standard library's own string functions.

use kyubi_core::attachment::{MimeKey, Sniffed, Stem, saved_name};

/// The allow-list of sniffed types, each with the extensions its files are
/// known by, its own first, as privacy-and-security.md lists them.
const KNOWN: [(MimeKey, &str); 17] = [
    (MimeKey::Jpeg, "jpg jpeg jpe jfif"),
    (MimeKey::Png, "png apng"),
    (MimeKey::Gif, "gif"),
    (MimeKey::Webp, "webp"),
    (MimeKey::Heic, "heic heif hif"),
    (MimeKey::Avif, "avif"),
    (MimeKey::Mp4, "mp4 m4v"),
    (MimeKey::Webm, "webm weba"),
    (MimeKey::QuickTime, "mov qt"),
    (MimeKey::Ogg, "ogg oga ogv opus"),
    (MimeKey::Mp3, "mp3"),
    (MimeKey::M4a, "m4a m4b"),
    (MimeKey::Flac, "flac"),
    (MimeKey::Wav, "wav wave"),
    (MimeKey::Pdf, "pdf ai"),
    (
        MimeKey::Zip,
        "zip docx xlsx pptx odt ods odp odg epub cbz 3mf",
    ),
    (
        MimeKey::Text,
        "txt md markdown csv tsv log json jsonl yaml yml toml cfg conf srt vtt ics vcf tex \
         bib diff patch asc rtf rs c h cpp hpp cc go java kt swift css sql obj stl",
    ),
];

/// What a file of no known type may be called beside those: data that
/// opening does not run.
const FURTHER: &str = "bin dat doc xls ppt 7z rar gz tgz bz2 xz zst tar lz4 \
     mkv avi flv mpg mpeg m2ts 3gp 3g2 ts aac mid amr aiff ape bmp tif tiff ico psd cr2 \
     nef arw dng exr hdr jxl ttf otf woff woff2 sqlite db parquet blend gltf glb pcap \
     pcapng gpg sig";

/// What no saved file is called, whatever it holds: what runs, what a
/// browser runs the scripts of, what is mounted, what the shell interprets,
/// and what fetches from an address it names.
const LEFT_OUT: &str = "html htm xhtml mht svg xml gpx js py sh bat cmd ps1 rb vbs wsf hta \
     ini reg ps eps exe scr com msi cpl chm jar apk command app pkg deb rpm appimage iso \
     img dmg vhd vhdx docm xlsm pptm wmv wma asf asx kml kmz torrent m3u m3u8 pls lnk url \
     library-ms searchconnector-ms scf desktop pif website theme search-ms appref-ms \
     webloc inetloc";

/// Every sniffed type with its own extension and the ones its files keep,
/// and last a file of no known type.
fn types() -> Vec<(Option<MimeKey>, &'static str, Vec<&'static str>)> {
    let mut any: Vec<&str> = FURTHER.split_whitespace().collect();
    let mut types = Vec::new();
    for (mime, list) in KNOWN {
        let list: Vec<&str> = list.split_whitespace().collect();
        any.extend(&list);
        types.push((Some(mime), list[0], list));
    }
    types.push((None, "bin", any));
    types
}

/// What the design does with a name that needs no cleaning, written apart
/// from the core: a listed extension stays, unless the name begins with a
/// full stop, and any other name gets the type's own after it.
fn expected(offered: &str, own: &str, kept: &[&str]) -> String {
    let stays = match offered.rsplit_once('.') {
        Some((before, extension)) => {
            !before.is_empty()
                && !offered.starts_with('.')
                && kept.contains(&extension.to_ascii_lowercase().as_str())
        }
        None => false,
    };
    if stays {
        offered.to_owned()
    } else {
        format!("{offered}.{own}")
    }
}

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

/// AT-18, AT-19 and AT-33 to AT-37: for every sniffed type and every offered
/// name, the saved name is the one the rule gives, ends in an extension
/// listed for the type, and is never one the shell interprets.
#[test]
fn at36_a_saved_name_ends_in_a_listed_extension() {
    let mut names = offered_names();
    let listed = KNOWN.iter().map(|(_, list)| *list);
    for extension in listed
        .chain([FURTHER, LEFT_OUT])
        .flat_map(str::split_whitespace)
    {
        let upper = extension.to_ascii_uppercase();
        names.extend([
            format!("file.{extension}"),
            format!("file.{upper}"),
            format!("a.{extension}.b"),
            format!(".{extension}"),
            format!(".file.{extension}"),
            format!("file{extension}"),
        ]);
    }
    let (mut stayed, mut added) = (0_u32, 0_u32);
    for (mime, own, kept) in types() {
        for stem in [Stem::Image, Stem::File] {
            let sniffed = Sniffed { stem, mime };
            for offered in &names {
                let saved = saved_name(sniffed, offered);
                let blank = offered.trim_end_matches(['.', ' ']).is_empty();
                let expected = if blank {
                    let image = matches!(stem, Stem::Image) && mime.is_some();
                    format!("{}.{own}", if image { "image" } else { "file" })
                } else {
                    expected(offered, own, &kept)
                };
                assert_eq!(saved, expected, "{offered:?}");
                if saved == *offered {
                    stayed += 1;
                } else {
                    added += 1;
                }
                // Of the answer itself.
                let extension = saved.rsplit('.').next().unwrap_or_default();
                assert!(kept.contains(&extension.to_ascii_lowercase().as_str()));
                assert!(!interpreted(&saved), "{saved:?}");
            }
        }
    }
    assert!(stayed > 500 && added > 1000, "{stayed} {added}");
}

/// AT-35: what is left out stays with no type, a known or an unknown one, and
/// no list holds it. No extension stands on two lists.
#[test]
fn at35_what_runs_or_fetches_is_on_no_list() {
    let mut all: Vec<&str> = KNOWN
        .iter()
        .flat_map(|(_, list)| list.split_whitespace())
        .chain(FURTHER.split_whitespace())
        .collect();
    for left_out in LEFT_OUT.split_whitespace() {
        assert!(!all.contains(&left_out), "{left_out}");
        let offered = format!("invoice.{left_out}");
        for (mime, own, _) in types() {
            let sniffed = Sniffed {
                stem: Stem::File,
                mime,
            };
            assert_eq!(saved_name(sniffed, &offered), format!("{offered}.{own}"));
        }
    }
    let count = all.len();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), count);
}

/// AT-38: a name too long for a file system is cut before its extension.
#[test]
fn at38_a_long_name_keeps_its_extension() {
    let long = "a".repeat(400);
    for (mime, _, kept) in types() {
        let sniffed = Sniffed {
            stem: Stem::File,
            mime,
        };
        for extension in kept {
            let offered = format!("{long}.{extension}");
            let saved = saved_name(sniffed, &offered);
            assert!(saved.len() <= 255, "{}", saved.len());
            assert!(saved.ends_with(&format!("a.{extension}")), "{saved}");
        }
    }
}

/// The cases of D300 and D302, one each.
#[test]
fn at36_the_designs_cases() {
    let of = |stem, mime| move |offered: &str| saved_name(Sniffed { stem, mime }, offered);
    let unknown = of(Stem::File, None);
    let jpeg = of(Stem::Image, Some(MimeKey::Jpeg));
    let zip = of(Stem::File, Some(MimeKey::Zip));
    let text = of(Stem::File, Some(MimeKey::Text));
    for (saved, expected) in [
        (jpeg("photo.jpeg"), "photo.jpeg"),
        (jpeg("photo.JPG"), "photo.JPG"),
        (jpeg("photo.png"), "photo.png.jpg"),
        (jpeg("invoice.lnk"), "invoice.lnk.jpg"),
        (jpeg(""), "image.jpg"),
        (zip("report.docx"), "report.docx"),
        (zip("photo.jpg"), "photo.jpg.zip"),
        (text("notes.md"), "notes.md"),
        (text("page.html"), "page.html.txt"),
        (text("film.ts"), "film.ts.txt"),
        (text(".tmux.conf"), ".tmux.conf.txt"),
        (unknown("setup.exe"), "setup.exe.bin"),
        (unknown("photo.jpg.scr"), "photo.jpg.scr.bin"),
        (unknown(".bashrc"), ".bashrc.bin"),
        (unknown("invoice.lnk. "), "invoice.lnk. .bin"),
        (unknown("report.docx"), "report.docx"),
        (unknown("film.mkv"), "film.mkv"),
        (unknown(""), "file.bin"),
        // AT-39: what Windows refuses in a name.
        (text("a<b>c\"d|e?f*g.txt"), "a_b_c_d_e_f_g.txt"),
        // AT-40: Windows' save dialog drops spaces from a name's start, so
        // that these would be saved as `.yarnrc.yml` and `NUL.txt`.
        (text(" .yarnrc.yml"), ".yarnrc.yml.txt"),
        (text("   notes.md"), "notes.md"),
        (text("\u{202e} .yarnrc.yml"), ".yarnrc.yml.txt"),
        (text(" NUL.txt"), "_NUL.txt"),
        (text("a .txt"), "a .txt"),
        (unknown("   "), "file.bin"),
        // AT-41: and puts in the values of environment variables.
        (text("%APPDATA%.txt"), "_APPDATA_.txt"),
        (text("100%.md"), "100_.md"),
    ] {
        assert_eq!(saved, expected);
    }
}
