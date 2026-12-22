// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The saved-file name: what the save dialog offers for a file someone sent.
//!
//! Component 17 of [verification.md](../../../../docs/verification.md),
//! properties AT-18, AT-19, AT-26 to AT-29 and AT-33 to AT-39. The sender
//! chooses an inbound file's name and extension, so "Save as" never takes
//! them as given
//! ([privacy-and-security.md](../../../../docs/privacy-and-security.md#saved-files)).
//! The operating system decides by a name's extension what a file is, and
//! for some extensions it reads the file as soon as a folder shows it: a
//! shortcut whose icon lives on another machine makes Windows contact that
//! machine and offer the user's credentials. [`saved_name`] gives the name
//! the dialog pre-fills, from the type sniffed from the file's bytes and
//! the name the sender offered.
//!
//! Since D300 the rule is a list of what is let through. An offered name
//! keeps its extension where that is one the sniffed type is known by, or,
//! for a type kyubi does not know, one of a fixed list of data that opening
//! does not run; any other name gets the type's own extension, or `.bin`,
//! after it. A name that begins with a full stop never stays as it is, since
//! programs read such a file by its name alone. So the last extension of
//! every saved name is on a list here, and none of those is one the shell
//! interprets. Since the owner's answer
//! to Q162 the name is also cleaned: it holds no character Windows refuses,
//! no control character and no bidirectional control, is no reserved device
//! name of Windows, and has at most 255 bytes.
//!
//! Extensions are compared ASCII case-insensitively, as the file systems
//! kyubi runs on compare them, and kept as they were written.
#![expect(
    clippy::manual_range_contains,
    reason = "the comparisons are the code-point ranges, written as their spec functions write them"
)]
#[cfg(verus_only)]
use super::{MimeKey, spec_extension, spec_neutral};
use super::{Sniffed, extension, neutral_name};
#[cfg(verus_only)]
use crate::network::{ends_folded, fold};
use crate::network::{ends_with_folded, utf8};
use vstd::prelude::*;

verus! {

/// AT-19. A name without the dots and spaces it ends in: its longest prefix
/// that ends in neither. Windows drops both from the end of a name, so they
/// do not count when a name's extension is judged.
pub closed spec fn spec_trimmed(name: Seq<u8>) -> Seq<u8>
    decreases name.len(),
{
    if name.len() > 0 && (name.last() == 0x2eu8 || name.last() == 0x20u8) {
        spec_trimmed(name.drop_last())
    } else {
        name
    }
}

/// The bytes of `.lnk`.
pub closed spec fn dot_lnk() -> Seq<u8> {
    seq![0x2eu8, 0x6cu8, 0x6eu8, 0x6bu8]
}

/// The bytes of `.url`.
pub closed spec fn dot_url() -> Seq<u8> {
    seq![0x2eu8, 0x75u8, 0x72u8, 0x6cu8]
}

/// The bytes of `.scf`.
pub closed spec fn dot_scf() -> Seq<u8> {
    seq![0x2eu8, 0x73u8, 0x63u8, 0x66u8]
}

/// The bytes of `.desktop`.
pub closed spec fn dot_desktop() -> Seq<u8> {
    seq![0x2eu8, 0x64u8, 0x65u8, 0x73u8, 0x6bu8, 0x74u8, 0x6fu8, 0x70u8]
}

/// The bytes of `.library-ms`.
pub closed spec fn dot_library_ms() -> Seq<u8> {
    seq![0x2eu8, 0x6cu8, 0x69u8, 0x62u8, 0x72u8, 0x61u8, 0x72u8, 0x79u8, 0x2du8, 0x6du8, 0x73u8]
}

/// The bytes of `.searchconnector-ms`.
pub closed spec fn dot_searchconnector_ms() -> Seq<u8> {
    seq![
        0x2eu8,
        0x73u8,
        0x65u8,
        0x61u8,
        0x72u8,
        0x63u8,
        0x68u8,
        0x63u8,
        0x6fu8,
        0x6eu8,
        0x6eu8,
        0x65u8,
        0x63u8,
        0x74u8,
        0x6fu8,
        0x72u8,
        0x2du8,
        0x6du8,
        0x73u8,
    ]
}

/// AT-26. The bytes of `.pif`.
pub closed spec fn dot_pif() -> Seq<u8> {
    seq![0x2eu8, 0x70u8, 0x69u8, 0x66u8]
}

/// AT-26. The bytes of `.website`.
pub closed spec fn dot_website() -> Seq<u8> {
    seq![0x2eu8, 0x77u8, 0x65u8, 0x62u8, 0x73u8, 0x69u8, 0x74u8, 0x65u8]
}

/// AT-26. The bytes of `.theme`.
pub closed spec fn dot_theme() -> Seq<u8> {
    seq![0x2eu8, 0x74u8, 0x68u8, 0x65u8, 0x6du8, 0x65u8]
}

/// AT-26. The bytes of `.search-ms`.
pub closed spec fn dot_search_ms() -> Seq<u8> {
    seq![0x2eu8, 0x73u8, 0x65u8, 0x61u8, 0x72u8, 0x63u8, 0x68u8, 0x2du8, 0x6du8, 0x73u8]
}

/// AT-26. The bytes of `.appref-ms`.
pub closed spec fn dot_appref_ms() -> Seq<u8> {
    seq![0x2eu8, 0x61u8, 0x70u8, 0x70u8, 0x72u8, 0x65u8, 0x66u8, 0x2du8, 0x6du8, 0x73u8]
}

/// AT-26. The bytes of `.webloc`.
pub closed spec fn dot_webloc() -> Seq<u8> {
    seq![0x2eu8, 0x77u8, 0x65u8, 0x62u8, 0x6cu8, 0x6fu8, 0x63u8]
}

/// AT-26. The bytes of `.inetloc`.
pub closed spec fn dot_inetloc() -> Seq<u8> {
    seq![0x2eu8, 0x69u8, 0x6eu8, 0x65u8, 0x74u8, 0x6cu8, 0x6fu8, 0x63u8]
}

/// AT-19, AT-26. Whether a name is one the shell interprets: without the dots and
/// spaces it ends in, it ends, in any ASCII case, in `.lnk`, `.url`,
/// `.library-ms`, `.searchconnector-ms`, `.scf` or `.desktop` (AT-19), or in
/// `.pif`, `.website`, `.theme`, `.search-ms`, `.appref-ms`, `.webloc` or
/// `.inetloc` (AT-26, since the owner's answer to Q162).
pub closed spec fn spec_shell_interpreted(name: Seq<u8>) -> bool {
    let trimmed = spec_trimmed(name);
    ends_folded(trimmed, dot_lnk()) || ends_folded(trimmed, dot_url()) || ends_folded(
        trimmed,
        dot_library_ms(),
    ) || ends_folded(trimmed, dot_searchconnector_ms()) || ends_folded(trimmed, dot_scf())
        || ends_folded(trimmed, dot_desktop()) || spec_shell_interpreted_more(trimmed)
}

/// AT-26. Whether a name that ends in no dot and no space ends, in any
/// ASCII case, in one of the seven extensions the owner's answer to Q162
/// added.
pub closed spec fn spec_shell_interpreted_more(trimmed: Seq<u8>) -> bool {
    ends_folded(trimmed, dot_pif()) || ends_folded(trimmed, dot_website()) || ends_folded(
        trimmed,
        dot_theme(),
    ) || ends_folded(trimmed, dot_search_ms()) || ends_folded(trimmed, dot_appref_ms())
        || ends_folded(trimmed, dot_webloc()) || ends_folded(trimmed, dot_inetloc())
}

/// AT-18. A full stop and the extension of a type on the allow-list, as
/// UTF-8 bytes.
pub closed spec fn spec_dot_extension(mime: MimeKey) -> Seq<u8> {
    vstd::utf8::encode_utf8(seq!['.'] + spec_extension(mime))
}

/// AT-27. Whether a character is a bidirectional override, embedding or
/// isolate control: U+202A to U+202E and U+2066 to U+2069. A name that
/// holds one can be drawn in another order than it is stored in, so that
/// `gpj.exe` behind a right-to-left override reads as ending in `.jpg`.
pub closed spec fn spec_bidi(c: char) -> bool {
    (0x202a <= c as u32 <= 0x202e) || (0x2066 <= c as u32 <= 0x2069)
}

/// AT-27, AT-39. Whether a character is replaced in a saved name: a path
/// separator (`/`, `\`), the colon, which separates a drive and a stream
/// from a name on Windows, the control characters, U+0000 to U+001F and
/// U+007F to U+009F, and, since D300, the six other characters Windows
/// refuses in a name (`spec_refused`).
pub closed spec fn spec_replaced(c: char) -> bool {
    c == '/' || c == '\\' || c == ':' || spec_refused(c) || (c as u32) < 0x20 || (0x7f <= c as u32
        <= 0x9f)
}

/// AT-39. Whether a character is one Windows refuses in a name besides the
/// separators, the colon and the control characters: `<`, `>`, `"`, `|`,
/// `?` and `*`.
pub closed spec fn spec_refused(c: char) -> bool {
    c == '<' || c == '>' || c == '"' || c == '|' || c == '?' || c == '*'
}

/// AT-27. Whether a character stays in a saved name as it is: it is neither
/// removed nor replaced.
pub closed spec fn spec_plain(c: char) -> bool {
    !spec_bidi(c) && !spec_replaced(c)
}

/// AT-27. A name cleaned, character by character and in order: a
/// bidirectional control is left out, a separator, a control character or
/// another character Windows refuses becomes `_`, and every other character
/// stays.
pub closed spec fn spec_cleaned(name: Seq<char>) -> Seq<char>
    decreases name.len(),
{
    if name.len() == 0 {
        name
    } else {
        let before = spec_cleaned(name.drop_last());
        let c = name.last();
        if spec_bidi(c) {
            before
        } else if spec_replaced(c) {
            before.push('_')
        } else {
            before.push(c)
        }
    }
}

/// The place of the last full stop of a name, if it has one.
pub closed spec fn spec_last_dot(name: Seq<char>) -> Option<int>
    decreases name.len(),
{
    if name.len() == 0 {
        None
    } else if name.last() == '.' {
        Some(name.len() - 1)
    } else {
        spec_last_dot(name.drop_last())
    }
}

/// AT-29. The extension a cut keeps: the name from its last full stop on,
/// when that full stop is not the name's first character and the extension
/// with its full stop has at most 16 bytes. A name without a full stop, a
/// name that only begins with one, and a name whose last full stop is
/// followed by more than that have no extension that is kept.
pub closed spec fn spec_kept_extension(name: Seq<char>) -> Seq<char> {
    match spec_last_dot(name) {
        Some(at) => {
            let extension = name.subrange(at, name.len() as int);
            if at > 0 && vstd::utf8::encode_utf8(extension).len() <= 16 {
                extension
            } else {
                Seq::empty()
            }
        },
        None => Seq::empty(),
    }
}

/// AT-29. The longest beginning of `stem` whose UTF-8 form has at most
/// `budget` bytes. It ends between two characters, never inside one.
pub closed spec fn spec_fitted(stem: Seq<char>, budget: int) -> Seq<char>
    decreases stem.len(),
{
    if stem.len() == 0 || vstd::utf8::encode_utf8(stem).len() <= budget {
        stem
    } else {
        spec_fitted(stem.drop_last(), budget)
    }
}

/// AT-29. The number of UTF-8 bytes an offered name is cut to. What the
/// rules then add (one `_`, a full stop and an extension of at most four
/// bytes) keeps the saved name within 255 bytes, the longest name of the
/// file systems kyubi runs on.
pub open spec fn spec_cut_bytes() -> int {
    240
}

/// AT-29. A name cut to at most 240 bytes of UTF-8. A name that is short
/// enough is itself. A longer one keeps its extension (`spec_kept_extension`)
/// and as much of what stands before it as fits.
pub closed spec fn spec_cut(name: Seq<char>) -> Seq<char> {
    if vstd::utf8::encode_utf8(name).len() <= spec_cut_bytes() {
        name
    } else {
        let extension = spec_kept_extension(name);
        spec_fitted(
            name.subrange(0, name.len() - extension.len()),
            spec_cut_bytes() - vstd::utf8::encode_utf8(extension).len(),
        ) + extension
    }
}

/// The beginning of a name up to its first full stop, or all of it.
pub closed spec fn spec_until_dot(name: Seq<char>) -> Seq<char>
    decreases name.len(),
{
    if name.len() == 0 || name[0] == '.' {
        Seq::empty()
    } else {
        seq![name[0]] + spec_until_dot(name.drop_first())
    }
}

/// A name without the spaces it ends in.
pub closed spec fn spec_without_end_spaces(name: Seq<char>) -> Seq<char>
    decreases name.len(),
{
    if name.len() > 0 && name.last() == ' ' {
        spec_without_end_spaces(name.drop_last())
    } else {
        name
    }
}

/// AT-28. The part of a name Windows reads a device from: what stands
/// before the first full stop, without the spaces that end it.
pub closed spec fn spec_base(name: Seq<char>) -> Seq<char> {
    spec_without_end_spaces(spec_until_dot(name))
}

/// Whether `c` is the ASCII letter given in its two cases.
pub closed spec fn spec_letter(c: char, lower: char, upper: char) -> bool {
    c == lower || c == upper
}

/// AT-28. Whether a character numbers a serial or a parallel port: the
/// digits `1` to `9`, and the superscript digits one, two and three
/// (U+00B9, U+00B2, U+00B3), which Windows reads as digits there.
pub closed spec fn spec_port_digit(c: char) -> bool {
    (0x31 <= c as u32 <= 0x39) || c as u32 == 0xb9 || c as u32 == 0xb2 || c as u32 == 0xb3
}

/// AT-28. Whether a name is a reserved device name of Windows, with or
/// without an extension: its base is `CON`, `PRN`, `AUX` or `NUL`, or `COM`
/// or `LPT` and one port digit, in any ASCII case.
pub closed spec fn spec_reserved(name: Seq<char>) -> bool {
    let base = spec_base(name);
    ||| {
        &&& base.len() == 3
        &&& {
            ||| (spec_letter(base[0], 'c', 'C') && spec_letter(base[1], 'o', 'O') && spec_letter(
                base[2],
                'n',
                'N',
            ))
            ||| (spec_letter(base[0], 'p', 'P') && spec_letter(base[1], 'r', 'R') && spec_letter(
                base[2],
                'n',
                'N',
            ))
            ||| (spec_letter(base[0], 'a', 'A') && spec_letter(base[1], 'u', 'U') && spec_letter(
                base[2],
                'x',
                'X',
            ))
            ||| (spec_letter(base[0], 'n', 'N') && spec_letter(base[1], 'u', 'U') && spec_letter(
                base[2],
                'l',
                'L',
            ))
        }
    }
    ||| {
        &&& base.len() == 4
        &&& spec_port_digit(base[3])
        &&& {
            ||| (spec_letter(base[0], 'c', 'C') && spec_letter(base[1], 'o', 'O') && spec_letter(
                base[2],
                'm',
                'M',
            ))
            ||| (spec_letter(base[0], 'l', 'L') && spec_letter(base[1], 'p', 'P') && spec_letter(
                base[2],
                't',
                'T',
            ))
        }
    }
}

/// AT-28. A name that is no reserved device name: the name itself, or the
/// name behind a `_` when it is one.
pub closed spec fn spec_unreserved(name: Seq<char>) -> Seq<char> {
    if spec_reserved(name) {
        seq!['_'] + name
    } else {
        name
    }
}

/// AT-33. The extension of a name: what follows its last full stop, when
/// that full stop is not the name's first character. A name without a full
/// stop, a name that only begins with one (`.bashrc`) and a name that ends
/// in one have the empty extension, which is on no list. Spaces at the end
/// belong to it, so an extension with a space behind it is on no list
/// either.
pub closed spec fn spec_name_extension(name: Seq<char>) -> Seq<char> {
    match spec_last_dot(name) {
        Some(at) => if at > 0 {
            name.subrange(at + 1, name.len() as int)
        } else {
            Seq::empty()
        },
        None => Seq::empty(),
    }
}

/// AT-33. An ASCII capital as its small letter, and any other character as
/// it is.
pub closed spec fn spec_lower(c: char) -> char {
    if 'A' <= c && c <= 'Z' {
        ((c as u8) + 0x20) as char
    } else {
        c
    }
}

/// AT-33. An extension as the lists are asked about it: each ASCII capital
/// as its small letter.
pub closed spec fn spec_folded(ext: Seq<char>) -> Seq<char> {
    Seq::new(ext.len(), |i: int| spec_lower(ext[i]))
}

/// AT-34. The extensions a sniffed type is known by, in small letters: its
/// own (`spec_extension`) first, and then further spellings and the formats
/// whose files are of that type, as a word processor's document is a ZIP
/// archive.
pub closed spec fn spec_type_extension(mime: MimeKey, ext: Seq<char>) -> bool {
    match mime {
        MimeKey::Jpeg => ext == "jpg"@ || ext == "jpeg"@ || ext == "jpe"@ || ext == "jfif"@,
        MimeKey::Png => ext == "png"@ || ext == "apng"@,
        MimeKey::Gif => ext == "gif"@,
        MimeKey::Webp => ext == "webp"@,
        MimeKey::Heic => ext == "heic"@ || ext == "heif"@ || ext == "hif"@,
        MimeKey::Avif => ext == "avif"@,
        MimeKey::Mp4 => ext == "mp4"@ || ext == "m4v"@,
        MimeKey::Webm => ext == "webm"@ || ext == "weba"@,
        MimeKey::QuickTime => ext == "mov"@ || ext == "qt"@,
        MimeKey::Ogg => ext == "ogg"@ || ext == "oga"@ || ext == "ogv"@ || ext == "opus"@,
        MimeKey::Mp3 => ext == "mp3"@,
        MimeKey::M4a => ext == "m4a"@ || ext == "m4b"@,
        MimeKey::Flac => ext == "flac"@,
        MimeKey::Wav => ext == "wav"@ || ext == "wave"@,
        MimeKey::Pdf => ext == "pdf"@ || ext == "ai"@,
        MimeKey::Zip => {
            ||| ext == "zip"@
            ||| ext == "docx"@
            ||| ext == "xlsx"@
            ||| ext == "pptx"@
            ||| ext == "odt"@
            ||| ext == "ods"@
            ||| ext == "odp"@
            ||| ext == "odg"@
            ||| ext == "epub"@
            ||| ext == "cbz"@
            ||| ext == "3mf"@
        },
        MimeKey::Text => spec_written_extension(ext) || spec_source_extension(ext),
    }
}

/// AT-34. The extensions of text that is no program's source: notes,
/// tables, records and settings.
pub closed spec fn spec_written_extension(ext: Seq<char>) -> bool {
    ||| ext == "txt"@
    ||| ext == "md"@
    ||| ext == "markdown"@
    ||| ext == "csv"@
    ||| ext == "tsv"@
    ||| ext == "log"@
    ||| ext == "json"@
    ||| ext == "jsonl"@
    ||| ext == "yaml"@
    ||| ext == "yml"@
    ||| ext == "toml"@
    ||| ext == "cfg"@
    ||| ext == "conf"@
    ||| ext == "srt"@
    ||| ext == "vtt"@
    ||| ext == "ics"@
    ||| ext == "vcf"@
    ||| ext == "tex"@
    ||| ext == "bib"@
    ||| ext == "diff"@
    ||| ext == "patch"@
    ||| ext == "asc"@
    ||| ext == "rtf"@
}

/// AT-34. The extensions of source text that no system runs on opening:
/// it is compiled first, or shown. A script's is not here (AT-35).
pub closed spec fn spec_source_extension(ext: Seq<char>) -> bool {
    ||| ext == "rs"@
    ||| ext == "c"@
    ||| ext == "h"@
    ||| ext == "cpp"@
    ||| ext == "hpp"@
    ||| ext == "cc"@
    ||| ext == "go"@
    ||| ext == "java"@
    ||| ext == "kt"@
    ||| ext == "swift"@
    ||| ext == "css"@
    ||| ext == "sql"@
    ||| ext == "obj"@
    ||| ext == "stl"@
}

/// AT-35. The extensions a file of a type kyubi does not know keeps besides
/// those of the known types: documents, archives, media and other data that
/// opening does not run.
pub closed spec fn spec_data_extension(ext: Seq<char>) -> bool {
    spec_packed_extension(ext) || spec_recorded_extension(ext) || spec_other_extension(ext)
}

/// AT-35. Bare data, documents and archives, `.bin` first: it is what a
/// type kyubi does not know has for its own extension.
pub closed spec fn spec_packed_extension(ext: Seq<char>) -> bool {
    ||| ext == "bin"@
    ||| ext == "dat"@
    ||| ext == "doc"@
    ||| ext == "xls"@
    ||| ext == "ppt"@
    ||| ext == "7z"@
    ||| ext == "rar"@
    ||| ext == "gz"@
    ||| ext == "tgz"@
    ||| ext == "bz2"@
    ||| ext == "xz"@
    ||| ext == "zst"@
    ||| ext == "tar"@
    ||| ext == "lz4"@
}

/// AT-35. Video, sound and images.
pub closed spec fn spec_recorded_extension(ext: Seq<char>) -> bool {
    ||| ext == "mkv"@
    ||| ext == "avi"@
    ||| ext == "flv"@
    ||| ext == "mpg"@
    ||| ext == "mpeg"@
    ||| ext == "m2ts"@
    ||| ext == "3gp"@
    ||| ext == "3g2"@
    ||| ext == "ts"@
    ||| ext == "aac"@
    ||| ext == "mid"@
    ||| ext == "amr"@
    ||| ext == "aiff"@
    ||| ext == "ape"@
    ||| ext == "bmp"@
    ||| ext == "tif"@
    ||| ext == "tiff"@
    ||| ext == "ico"@
    ||| ext == "psd"@
    ||| ext == "cr2"@
    ||| ext == "nef"@
    ||| ext == "arw"@
    ||| ext == "dng"@
    ||| ext == "exr"@
    ||| ext == "hdr"@
    ||| ext == "jxl"@
}

/// AT-35. Fonts, databases, models, captures and signatures.
pub closed spec fn spec_other_extension(ext: Seq<char>) -> bool {
    ||| ext == "ttf"@
    ||| ext == "otf"@
    ||| ext == "woff"@
    ||| ext == "woff2"@
    ||| ext == "sqlite"@
    ||| ext == "db"@
    ||| ext == "parquet"@
    ||| ext == "blend"@
    ||| ext == "gltf"@
    ||| ext == "glb"@
    ||| ext == "pcap"@
    ||| ext == "pcapng"@
    ||| ext == "gpg"@
    ||| ext == "sig"@
}

/// AT-36. Whether a name keeps an extension, given in small letters, under
/// what was sniffed: a type on the allow-list keeps those it is known by,
/// and a file of any other type keeps those of every type and of the
/// further data.
pub closed spec fn spec_listed(mime: Option<MimeKey>, ext: Seq<char>) -> bool {
    match mime {
        Some(mime) => spec_type_extension(mime, ext),
        None => (exists|any: MimeKey| spec_type_extension(any, ext)) || spec_data_extension(ext),
    }
}

/// AT-36. The extension a name gets when it keeps none: the sniffed type's
/// own, or `bin` for a type without an entry.
pub closed spec fn spec_own_extension(mime: Option<MimeKey>) -> Seq<char> {
    match mime {
        Some(mime) => spec_extension(mime),
        None => "bin"@,
    }
}

/// AT-36. Whether a name's first character is a full stop. Programs read
/// their settings from files so named without anyone opening them:
/// `.bashrc`, and just so `.tmux.conf`, `.alacritty.toml` and `.yarnrc.yml`,
/// whose extensions are listed for text.
pub closed spec fn spec_dotfile(name: Seq<char>) -> bool {
    name.len() > 0 && name[0] == '.'
}

/// AT-36. A name with an extension its content allows: the name itself when
/// its first character is no full stop and its extension is listed for what
/// was sniffed, in any ASCII case, and otherwise the name with a full stop
/// and the type's own extension, or `.bin`, appended.
pub closed spec fn spec_extended(sniffed: Sniffed, name: Seq<char>) -> Seq<char> {
    if !spec_dotfile(name) && spec_listed(sniffed.mime, spec_folded(spec_name_extension(name))) {
        name
    } else {
        (name + seq!['.']) + spec_own_extension(sniffed.mime)
    }
}

/// AT-18, AT-26 to AT-29 and AT-33 to AT-39. The name the save dialog
/// pre-fills, in this order. The offered name is cleaned (AT-27, AT-39) and
/// cut (AT-29). A name that is then empty once its trailing dots and spaces
/// are gone gives the neutral name of the sniffed type (AT-1). Any other is
/// kept from being a reserved device name (AT-28), and keeps its extension
/// or gets one after it (AT-36).
pub closed spec fn spec_saved_name(sniffed: Sniffed, offered: Seq<char>) -> Seq<char> {
    let cut = spec_cut(spec_cleaned(offered));
    if spec_trimmed(vstd::utf8::encode_utf8(cut)).len() == 0 {
        spec_neutral(sniffed)
    } else {
        spec_extended(sniffed, spec_unreserved(cut))
    }
}

/// The length of a name without the dots and spaces it ends in.
fn trimmed_len(name: &[u8]) -> (end: usize)
    ensures
        end <= name@.len(),
        name@.subrange(0, end as int) == spec_trimmed(name@),
{
    let mut end = name.len();
    proof {
        assert(name@.subrange(0, end as int) =~= name@);
    }
    while end > 0 && (name[end - 1] == 0x2e || name[end - 1] == 0x20)
        invariant
            end <= name@.len(),
            spec_trimmed(name@.subrange(0, end as int)) == spec_trimmed(name@),
        decreases end,
    {
        proof {
            assert(name@.subrange(0, end as int).drop_last() =~= name@.subrange(0, end - 1));
        }
        end -= 1;
    }
    end
}

/// Whether a name is one the shell interprets.
fn shell_interpreted(name: &[u8]) -> (r: bool)
    ensures
        r == spec_shell_interpreted(name@),
{
    let lnk: [u8; 4] = [0x2e, 0x6c, 0x6e, 0x6b];
    let url: [u8; 4] = [0x2e, 0x75, 0x72, 0x6c];
    let scf: [u8; 4] = [0x2e, 0x73, 0x63, 0x66];
    let desktop: [u8; 8] = [0x2e, 0x64, 0x65, 0x73, 0x6b, 0x74, 0x6f, 0x70];
    let library: [u8; 11] = [0x2e, 0x6c, 0x69, 0x62, 0x72, 0x61, 0x72, 0x79, 0x2d, 0x6d, 0x73];
    let connector: [u8; 19] = [
        0x2e,
        0x73,
        0x65,
        0x61,
        0x72,
        0x63,
        0x68,
        0x63,
        0x6f,
        0x6e,
        0x6e,
        0x65,
        0x63,
        0x74,
        0x6f,
        0x72,
        0x2d,
        0x6d,
        0x73,
    ];
    let end = trimmed_len(name);
    ends_with_folded(name, end, lnk.as_slice()) || ends_with_folded(name, end, url.as_slice())
        || ends_with_folded(name, end, library.as_slice()) || ends_with_folded(
        name,
        end,
        connector.as_slice(),
    ) || ends_with_folded(name, end, scf.as_slice()) || ends_with_folded(
        name,
        end,
        desktop.as_slice(),
    ) || shell_interpreted_more(name, end)
}

/// Whether the first `end` bytes of a name, which end in no dot and no
/// space, end in one of the seven extensions AT-26 added.
fn shell_interpreted_more(name: &[u8], end: usize) -> (r: bool)
    requires
        end <= name@.len(),
    ensures
        r == spec_shell_interpreted_more(name@.subrange(0, end as int)),
{
    let pif: [u8; 4] = [0x2e, 0x70, 0x69, 0x66];
    let website: [u8; 8] = [0x2e, 0x77, 0x65, 0x62, 0x73, 0x69, 0x74, 0x65];
    let theme: [u8; 6] = [0x2e, 0x74, 0x68, 0x65, 0x6d, 0x65];
    let search: [u8; 10] = [0x2e, 0x73, 0x65, 0x61, 0x72, 0x63, 0x68, 0x2d, 0x6d, 0x73];
    let appref: [u8; 10] = [0x2e, 0x61, 0x70, 0x70, 0x72, 0x65, 0x66, 0x2d, 0x6d, 0x73];
    let webloc: [u8; 7] = [0x2e, 0x77, 0x65, 0x62, 0x6c, 0x6f, 0x63];
    let inetloc: [u8; 8] = [0x2e, 0x69, 0x6e, 0x65, 0x74, 0x6c, 0x6f, 0x63];
    ends_with_folded(name, end, pif.as_slice()) || ends_with_folded(name, end, website.as_slice())
        || ends_with_folded(name, end, theme.as_slice()) || ends_with_folded(
        name,
        end,
        search.as_slice(),
    ) || ends_with_folded(name, end, appref.as_slice()) || ends_with_folded(
        name,
        end,
        webloc.as_slice(),
    ) || ends_with_folded(name, end, inetloc.as_slice())
}

/// Whether a character is a bidirectional control (AT-27).
fn is_bidi(c: char) -> (r: bool)
    ensures
        r == spec_bidi(c),
{
    let u = c as u32;
    (0x202a <= u && u <= 0x202e) || (0x2066 <= u && u <= 0x2069)
}

/// Whether a character is replaced by `_` (AT-27).
fn is_replaced(c: char) -> (r: bool)
    ensures
        r == spec_replaced(c),
{
    let u = c as u32;
    c == '/' || c == '\\' || c == ':' || u < 0x20 || (0x7f <= u && u <= 0x9f)
}

/// The offered name cleaned, character by character (AT-27).
fn cleaned(offered: &str) -> (chars: Vec<char>)
    ensures
        chars@ == spec_cleaned(offered@),
{
    let mut chars: Vec<char> = Vec::new();
    for c in it: offered.chars()
        invariant
            it.seq() == offered@,
            chars@ == spec_cleaned(offered@.subrange(0, it.index())),
    {
        proof {
            let i = it.index();
            assert(c == offered@[i]);
            assert(offered@.subrange(0, i + 1).drop_last() =~= offered@.subrange(0, i));
        }
        if is_bidi(c) {
        } else if is_replaced(c) {
            chars.push('_');
        } else {
            chars.push(c);
        }
    }
    proof {
        assert(offered@.subrange(0, offered@.len() as int) =~= offered@);
    }
    chars
}

/// Whether the UTF-8 form of a name has at most 240 bytes (AT-29). It
/// counts no further than it must, so the count never overflows.
fn fits(name: &[char]) -> (fits: bool)
    ensures
        fits == (vstd::utf8::encode_utf8(name@).len() <= spec_cut_bytes()),
{
    let mut at: usize = 0;
    let mut count: usize = 0;
    while at < name.len() && count <= 240
        invariant
            at <= name@.len(),
            count == vstd::utf8::encode_utf8(name@.subrange(0, at as int)).len(),
            count <= 244,
        decreases name.len() - at,
    {
        proof {
            lemma_encode_step(name@, at as int);
        }
        count += name[at].len_utf8();
        at += 1;
    }
    proof {
        lemma_encode_split(name@, at as int);
    }
    count <= 240
}

/// Where the extension a cut keeps begins, and its number of UTF-8 bytes;
/// `None` when a cut keeps none (AT-29).
fn kept_extension(name: &[char]) -> (kept: Option<(usize, usize)>)
    ensures
        match kept {
            Some((at, bytes)) => {
                &&& 0 < at < name@.len()
                &&& spec_kept_extension(name@) == name@.subrange(at as int, name@.len() as int)
                &&& bytes == vstd::utf8::encode_utf8(spec_kept_extension(name@)).len()
                &&& bytes <= 16
            },
            None => spec_kept_extension(name@) == Seq::<char>::empty(),
        },
{
    let mut i: usize = name.len();
    let mut count: usize = 0;
    while i > 0 && name[i - 1] != '.' && count <= 16
        invariant
            i <= name@.len(),
            count == vstd::utf8::encode_utf8(name@.subrange(i as int, name@.len() as int)).len(),
            count <= 20,
            forall|k: int| i <= k < name@.len() ==> #[trigger] name@[k] != '.',
        decreases i,
    {
        proof {
            lemma_encode_front(name@, (i - 1) as int);
        }
        count += name[i - 1].len_utf8();
        i -= 1;
    }
    proof {
        lemma_last_dot(name@);
    }
    if i > 0 && name[i - 1] == '.' && count < 16 && i > 1 {
        proof {
            lemma_encode_front(name@, (i - 1) as int);
            assert(spec_last_dot(name@) == Some((i - 1) as int));
        }
        Some((i - 1, count + 1))
    } else {
        proof {
            match spec_last_dot(name@) {
                Some(at) => {
                    if at < i - 1 || (at == i - 1 && count >= 16) {
                        lemma_encode_split(name@.subrange(at, name@.len() as int), i - at);
                        assert(name@.subrange(at, name@.len() as int).subrange(
                            i - at,
                            name@.len() - at,
                        ) =~= name@.subrange(i as int, name@.len() as int));
                    }
                },
                None => {},
            }
        }
        None
    }
}

/// The number of characters `spec_fitted` keeps of the first `end`
/// characters of a name: the most whose UTF-8 form has at most `budget`
/// bytes (AT-29).
fn fitted_len(name: &[char], end: usize, budget: usize) -> (keep: usize)
    requires
        end <= name@.len(),
        budget <= 240,
    ensures
        keep <= end,
        name@.subrange(0, keep as int) == spec_fitted(name@.subrange(0, end as int), budget as int),
{
    let mut at: usize = 0;
    let mut count: usize = 0;
    while at < end && count + name[at].len_utf8() <= budget
        invariant
            at <= end <= name@.len(),
            budget <= 240,
            count == vstd::utf8::encode_utf8(name@.subrange(0, at as int)).len(),
            count <= budget,
        decreases end - at,
    {
        proof {
            lemma_encode_step(name@, at as int);
        }
        count += name[at].len_utf8();
        at += 1;
    }
    proof {
        let stem = name@.subrange(0, end as int);
        assert(stem.subrange(0, at as int) =~= name@.subrange(0, at as int));
        if at < end {
            lemma_encode_step(name@, at as int);
            assert(stem.subrange(0, at + 1) =~= name@.subrange(0, at + 1));
        }
        lemma_fitted_greedy(stem, budget as int, at as int, end as int);
        assert(stem.subrange(0, end as int) =~= stem);
    }
    at
}

/// A name cut to at most 240 bytes of UTF-8, keeping its extension
/// (AT-29).
fn cut(name: Vec<char>) -> (cut: Vec<char>)
    ensures
        cut@ == spec_cut(name@),
{
    if fits(name.as_slice()) {
        return name;
    }
    let (start, bytes) = match kept_extension(name.as_slice()) {
        Some((at, bytes)) => (at, bytes),
        None => (name.len(), 0),
    };
    proof {
        assert(name@.subrange(name@.len() as int, name@.len() as int) =~= Seq::<char>::empty());
        assert(start + spec_kept_extension(name@).len() == name@.len());
    }
    let keep = fitted_len(name.as_slice(), start, 240 - bytes);
    let mut cut: Vec<char> = Vec::new();
    let mut at: usize = 0;
    while at < keep
        invariant
            keep <= start <= name@.len(),
            at <= keep,
            cut@ == name@.subrange(0, at as int),
        decreases keep - at,
    {
        proof {
            assert(name@.subrange(0, at + 1) =~= name@.subrange(0, at as int).push(
                name@[at as int],
            ));
        }
        cut.push(name[at]);
        at += 1;
    }
    let mut at: usize = start;
    while at < name.len()
        invariant
            keep <= start <= at <= name@.len(),
            cut@ == name@.subrange(0, keep as int) + name@.subrange(start as int, at as int),
        decreases name.len() - at,
    {
        proof {
            assert(name@.subrange(start as int, at + 1) =~= name@.subrange(
                start as int,
                at as int,
            ).push(name@[at as int]));
        }
        cut.push(name[at]);
        at += 1;
    }
    cut
}

/// Whether a character is the ASCII letter given in its two cases.
fn letter(c: char, lower: char, upper: char) -> (r: bool)
    ensures
        r == spec_letter(c, lower, upper),
{
    c == lower || c == upper
}

/// Whether a name is a reserved device name of Windows (AT-28).
fn reserved(name: &[char]) -> (r: bool)
    ensures
        r == spec_reserved(name@),
{
    let mut dot: usize = 0;
    while dot < name.len() && name[dot] != '.'
        invariant
            dot <= name@.len(),
            forall|k: int| 0 <= k < dot ==> #[trigger] name@[k] != '.',
        decreases name.len() - dot,
    {
        dot += 1;
    }
    let mut end: usize = dot;
    while end > 0 && name[end - 1] == ' '
        invariant
            end <= dot <= name@.len(),
            forall|k: int| end <= k < dot ==> #[trigger] name@[k] == ' ',
        decreases end,
    {
        end -= 1;
    }
    proof {
        lemma_base(name@, dot as int, end as int);
    }
    if end == 3 {
        (letter(name[0], 'c', 'C') && letter(name[1], 'o', 'O') && letter(name[2], 'n', 'N')) || (
        letter(name[0], 'p', 'P') && letter(name[1], 'r', 'R') && letter(name[2], 'n', 'N')) || (
        letter(name[0], 'a', 'A') && letter(name[1], 'u', 'U') && letter(name[2], 'x', 'X')) || (
        letter(name[0], 'n', 'N') && letter(name[1], 'u', 'U') && letter(name[2], 'l', 'L'))
    } else if end == 4 {
        let u = name[3] as u32;
        let digit = (0x31 <= u && u <= 0x39) || u == 0xb9 || u == 0xb2 || u == 0xb3;
        digit && ((letter(name[0], 'c', 'C') && letter(name[1], 'o', 'O') && letter(
            name[2],
            'm',
            'M',
        )) || (letter(name[0], 'l', 'L') && letter(name[1], 'p', 'P') && letter(name[2], 't', 'T')))
    } else {
        false
    }
}

/// A name that is no reserved device name: `_` before it when it is one
/// (AT-28).
fn unreserved(name: Vec<char>) -> (kept: Vec<char>)
    ensures
        kept@ == spec_unreserved(name@),
{
    if !reserved(name.as_slice()) {
        return name;
    }
    let mut kept: Vec<char> = Vec::new();
    kept.push('_');
    let mut at: usize = 0;
    while at < name.len()
        invariant
            at <= name@.len(),
            kept@ == seq!['_'] + name@.subrange(0, at as int),
        decreases name.len() - at,
    {
        proof {
            assert(name@.subrange(0, at + 1) =~= name@.subrange(0, at as int).push(
                name@[at as int],
            ));
            assert(seq!['_'] + name@.subrange(0, at + 1) =~= (seq!['_'] + name@.subrange(
                0,
                at as int,
            )).push(name@[at as int]));
        }
        kept.push(name[at]);
        at += 1;
    }
    proof {
        assert(name@.subrange(0, name@.len() as int) =~= name@);
    }
    kept
}

/// The characters as a string.
fn text(chars: &[char]) -> (text: String)
    ensures
        text@ == chars@,
{
    let mut text = String::new();
    let mut at: usize = 0;
    while at < chars.len()
        invariant
            at <= chars@.len(),
            text@ == chars@.subrange(0, at as int),
        decreases chars.len() - at,
    {
        proof {
            assert(chars@.subrange(0, at + 1) =~= chars@.subrange(0, at as int).push(
                chars@[at as int],
            ));
        }
        text.push(chars[at]);
        at += 1;
    }
    proof {
        assert(chars@.subrange(0, chars@.len() as int) =~= chars@);
    }
    text
}

/// A name that keeps its extension or gets one after it (AT-36). The body is
/// still the rule of AT-18 and AT-19 before D300, so it fails its contract:
/// the ledger's entry "Attachment decisions (the extension a saved name
/// keeps)".
fn extended(sniffed: Sniffed, name: String) -> (extended: String)
    ensures
        extended@ == spec_extended(sniffed, name@),
{
    match sniffed.mime {
        Some(mime) => {
            let mut dotted = ".".to_owned();
            dotted.push_str(extension(mime));
            let ends = {
                let bytes = utf8(name.as_str());
                let suffix = utf8(dotted.as_str());
                proof {
                    reveal_strlit(".");
                    assert(bytes@.subrange(0, bytes@.len() as int) =~= bytes@);
                    assert(dotted@ =~= seq!['.'] + spec_extension(mime));
                }
                ends_with_folded(bytes, bytes.len(), suffix)
            };
            if ends {
                name
            } else {
                let ghost before = name@;
                let mut extended = name;
                extended.push('.');
                extended.push_str(extension(mime));
                proof {
                    assert(extended@ =~= (before + seq!['.']) + spec_extension(mime));
                }
                extended
            }
        },
        None => if shell_interpreted(utf8(name.as_str())) {
            let mut extended = name;
            extended.push_str(".bin");
            extended
        } else {
            name
        },
    }
}

/// Gives the name the save dialog pre-fills for an inbound file, from the
/// type sniffed from its bytes and the name its sender offered.
///
/// - AT-33: a name's extension is what follows its last full stop, when that
///   is not its first character; it is compared ASCII case-insensitively and
///   kept as written.
/// - AT-36: a name whose first character is a full stop never stays as it
///   is: it always gets the type's own extension, or `.bin`, after it.
/// - AT-34, AT-36: for a type on the allow-list any other name stays when its
///   extension is one the type is known by, and gets a full stop and the
///   type's own extension after it otherwise. This supersedes AT-18's "it
///   is the offered name when that already ends in the type's extension".
/// - AT-35, AT-36: for a type without an entry it stays when its extension
///   is one of any type's or of the further data, and gets `.bin` after it
///   otherwise. This supersedes AT-19's and AT-26's "any other is offered
///   as it is".
/// - AT-18: an offered name with nothing but dots and spaces gives the
///   neutral name of the type.
/// - AT-37, AT-19, AT-26: so the last extension of every answer is listed,
///   and no answer is a name the shell interprets, by any of the thirteen
///   extensions of AT-19 and AT-26.
/// - AT-27, AT-39: the name holds no path separator, no colon, none of `<`,
///   `>`, `"`, `|`, `?` and `*`, no control character and no bidirectional
///   override, embedding or isolate: each of these characters in the offered
///   name is replaced by `_`, and each bidirectional control is left out.
/// - AT-28: the name is no reserved device name of Windows (`CON`, `PRN`,
///   `AUX`, `NUL`, `COM1` to `COM9`, `LPT1` to `LPT9`, with or without an
///   extension): such a name gets a `_` before it.
/// - AT-29, AT-38: the name has at most 255 bytes of UTF-8. An offered name
///   of more than 240 is cut between two characters, and an extension it
///   would have kept is kept through the cut.
/// - AT-8: no precondition, no panic.
pub fn saved_name(sniffed: Sniffed, offered: &str) -> (name: String)
    ensures
        name@ == spec_saved_name(sniffed, offered@),
        !spec_shell_interpreted(vstd::utf8::encode_utf8(name@)),
        name@.len() > 0,
        // What follows is said of the answer itself, whatever was offered
        // and without the rule's own functions where a literal says it.
        // The name is not blank.
        spec_trimmed(vstd::utf8::encode_utf8(name@)).len() > 0,
        // AT-37. Its extension is on the list for what was sniffed.
        spec_listed(sniffed.mime, spec_folded(spec_name_extension(name@))),
        // AT-36. An answer that begins with a full stop ends in the type's own
        // extension, whatever other extension is listed, and an offered name
        // that begins with one and is not cut is never the answer.
        name@[0] == '.' ==> (seq!['.'] + spec_own_extension(sniffed.mime)).is_suffix_of(name@),
        offered@.len() > 0 && offered@[0] == '.' && vstd::utf8::encode_utf8(offered@).len() <= 240
            ==> name@ != offered@,
        // AT-27, AT-39. No separator, no colon, no other character Windows
        // refuses, no control character, no bidirectional control.
        forall|k: int|
            0 <= k < name@.len() ==> {
                let c = #[trigger] name@[k];
                &&& c != '/'
                &&& c != '\\'
                &&& c != ':'
                &&& c != '<'
                &&& c != '>'
                &&& c != '"'
                &&& c != '|'
                &&& c != '?'
                &&& c != '*'
                &&& c as u32 >= 0x20
                &&& !(0x7f <= c as u32 <= 0x9f)
                &&& !(0x202a <= c as u32 <= 0x202e)
                &&& !(0x2066 <= c as u32 <= 0x2069)
            },
        // AT-28. No reserved device name.
        !spec_reserved(name@),
        // AT-29. Within the longest name the file systems allow.
        vstd::utf8::encode_utf8(name@).len() <= 255,
{
    proof {
        lemma_at19_never_a_name_the_shell_interprets(sniffed, offered@);
        lemma_at36_the_name_stays_or_gets_one_extension(sniffed, offered@);
        lemma_saved_name_is_clean(sniffed, offered@);
    }
    let cut = cut(cleaned(offered));
    let blank = {
        let cut_text = text(cut.as_slice());
        let bytes = utf8(cut_text.as_str());
        trimmed_len(bytes) == 0
    };
    if blank {
        return neutral_name(sniffed);
    }
    let kept = unreserved(cut);
    extended(sniffed, text(kept.as_slice()))
}

/// AT-36, and AT-18 as it stands since D300. With `kept` the name that was
/// cleaned, cut and kept from being a device name: when it is not blank, the
/// saved name is `kept` exactly when `kept` does not begin with a full stop
/// and its extension is listed for what was sniffed, and otherwise `kept`, a
/// full stop and the type's own extension, or `bin` for a type without an
/// entry; nothing else is added and nothing is put in an extension's place. A
/// name that is blank once cleaned and cut gives the neutral name. And
/// nothing is taken away from an
/// offered name that needs no cleaning: one whose every character is plain,
/// that is no device name and has at most 240 bytes is the beginning of its
/// saved name.
pub proof fn lemma_at36_the_name_stays_or_gets_one_extension(sniffed: Sniffed, offered: Seq<char>)
    ensures
        ({
            let cut = spec_cut(spec_cleaned(offered));
            let kept = spec_unreserved(cut);
            let saved = spec_saved_name(sniffed, offered);
            let blank = spec_trimmed(vstd::utf8::encode_utf8(cut)).len() == 0;
            let listed = spec_listed(sniffed.mime, spec_folded(spec_name_extension(kept)));
            &&& blank ==> saved == spec_neutral(sniffed)
            &&& !blank ==> (saved == kept <==> kept[0] != '.' && listed)
            &&& !blank && (kept[0] == '.' || !listed) ==> match sniffed.mime {
                Some(mime) => saved == (kept + seq!['.']) + spec_extension(mime),
                None => saved == kept + ".bin"@,
            }
        }),
        (forall|k: int| 0 <= k < offered.len() ==> spec_plain(#[trigger] offered[k]))
            && !spec_reserved(offered) && vstd::utf8::encode_utf8(offered).len() <= 240
            && spec_trimmed(vstd::utf8::encode_utf8(offered)).len() > 0 ==> offered.is_prefix_of(
            spec_saved_name(sniffed, offered),
        ),
{
}

/// AT-36. A saved name offered again for the same content, unless the cut
/// would shorten it: one that does not begin with a full stop is saved as it
/// is, so the rule adds an extension to it once, and one that does gets the
/// type's own extension once more.
pub proof fn lemma_at36_a_saved_name_stays(sniffed: Sniffed, offered: Seq<char>)
    ensures
        ({
            let saved = spec_saved_name(sniffed, offered);
            let again = spec_saved_name(sniffed, saved);
            vstd::utf8::encode_utf8(saved).len() <= 240 ==> {
                &&& saved[0] != '.' ==> again == saved
                &&& saved[0] == '.' ==> again == (saved + seq!['.']) + spec_own_extension(
                    sniffed.mime,
                )
            }
        }),
{
}

/// AT-36. An offered name that begins with a full stop never stays, whatever
/// its extension is and whatever was sniffed. Cleaned and cut it still begins
/// with that full stop, and when it is not blank its saved name is it, a full
/// stop and the type's own extension. So one of at most 240 bytes is never its
/// own saved name.
pub proof fn lemma_at36_a_dotfile_never_stays(sniffed: Sniffed, offered: Seq<char>)
    ensures
        offered.len() > 0 && offered[0] == '.' ==> ({
            let cut = spec_cut(spec_cleaned(offered));
            let saved = spec_saved_name(sniffed, offered);
            &&& cut.len() > 0
            &&& cut[0] == '.'
            &&& spec_trimmed(vstd::utf8::encode_utf8(cut)).len() > 0 ==> saved == (cut + seq!['.'])
                + spec_own_extension(sniffed.mime)
            &&& vstd::utf8::encode_utf8(offered).len() <= 240 ==> saved != offered
        }),
{
}

/// AT-36. No other step of the rule gives a name a full stop at its beginning
/// or takes one away: the cut keeps a name's first character, a device name
/// does not begin with a full stop and gets a `_`, and no neutral name begins
/// with one. So a saved name begins with a full stop exactly when the cleaned
/// name does and is not blank after the cut.
pub proof fn lemma_at36_only_a_dotfile_gives_one(sniffed: Sniffed, name: Seq<char>)
    ensures
        name.len() > 0 ==> {
            &&& spec_cut(name).len() > 0
            &&& spec_cut(name)[0] == name[0]
            &&& spec_unreserved(name)[0] == '.' <==> name[0] == '.'
        },
        spec_neutral(sniffed)[0] != '.',
        ({
            let cleaned = spec_cleaned(name);
            spec_saved_name(sniffed, name)[0] == '.' <==> {
                &&& cleaned.len() > 0
                &&& cleaned[0] == '.'
                &&& spec_trimmed(vstd::utf8::encode_utf8(spec_cut(cleaned))).len() > 0
            }
        }),
{
}

/// AT-36 in values: D300's own examples first, and then one name for each
/// way a name keeps its extension or gets another, whole through the rule
/// and whatever the file is sent as.
pub proof fn lemma_at36_saved_names_in_values(stem: super::Stem)
    ensures
        ({
            let known = |mime: MimeKey| Sniffed { stem, mime: Some(mime) };
            let unknown = Sniffed { stem, mime: None };
            // D300's examples.
            &&& spec_saved_name(known(MimeKey::Jpeg), "photo.jpeg"@) == "photo.jpeg"@
            &&& spec_saved_name(known(MimeKey::Zip), "report.docx"@) == "report.docx"@
            &&& spec_saved_name(known(MimeKey::Text), "notes.md"@) == "notes.md"@
            &&& spec_saved_name(unknown, "setup.exe"@) == "setup.exe.bin"@
            &&& spec_saved_name(unknown, "photo.jpg.scr"@) == "photo.jpg.scr.bin"@
            &&& spec_saved_name(unknown, ".bashrc"@)
                == ".bashrc.bin"@
            // Kept as written, in any ASCII case.
            &&& spec_saved_name(known(MimeKey::Jpeg), "photo.JPG"@) == "photo.JPG"@
            &&& spec_saved_name(unknown, "film.MkV"@)
                == "film.MkV"@
            // Another type's extension, a page's, an image's that runs scripts.
            &&& spec_saved_name(known(MimeKey::Jpeg), "photo.png"@) == "photo.png.jpg"@
            &&& spec_saved_name(known(MimeKey::Text), "page.html"@) == "page.html.txt"@
            &&& spec_saved_name(known(MimeKey::Text), "drawing.svg"@) == "drawing.svg.txt"@
            &&& spec_saved_name(known(MimeKey::Zip), "app.apk"@)
                == "app.apk.zip"@
            // A type without an entry keeps a known type's extension too.
            &&& spec_saved_name(unknown, "notes.md"@) == "notes.md"@
            &&& spec_saved_name(unknown, "a.tar.gz"@)
                == "a.tar.gz"@
            // A first full stop: the type's own extension always comes after
            // it, also where the name has a listed one or that very one.
            &&& spec_saved_name(known(MimeKey::Text), ".tmux.conf"@) == ".tmux.conf.txt"@
            &&& spec_saved_name(known(MimeKey::Text), ".alacritty.toml"@) == ".alacritty.toml.txt"@
            &&& spec_saved_name(known(MimeKey::Text), ".yarnrc.yml"@) == ".yarnrc.yml.txt"@
            &&& spec_saved_name(known(MimeKey::Text), ".bashrc"@) == ".bashrc.txt"@
            &&& spec_saved_name(known(MimeKey::Text), ".notes.txt"@) == ".notes.txt.txt"@
            &&& spec_saved_name(known(MimeKey::Text), "tmux.conf"@) == "tmux.conf"@
            &&& spec_saved_name(known(MimeKey::Text), "/.tmux.conf"@) == "_.tmux.conf"@
            &&& spec_saved_name(unknown, ".tmux.conf"@)
                == ".tmux.conf.bin"@
            // Phones' sound and video, and what one list each costs.
            &&& spec_saved_name(known(MimeKey::Webm), "voice.weba"@) == "voice.weba"@
            &&& spec_saved_name(unknown, "clip.3gp"@) == "clip.3gp"@
            &&& spec_saved_name(known(MimeKey::Mp4), "song.m4a"@) == "song.m4a.mp4"@
            &&& spec_saved_name(known(MimeKey::Text), "track.gpx"@)
                == "track.gpx.txt"@
            // No extension, and one behind which a name ends in a dot or a
            // space.
            &&& spec_saved_name(known(MimeKey::Jpeg), "photo"@) == "photo.jpg"@
            &&& spec_saved_name(known(MimeKey::Jpeg), ".jpg"@) == ".jpg.jpg"@
            &&& spec_saved_name(unknown, "photo"@) == "photo.bin"@
            &&& spec_saved_name(unknown, "x.pdf."@) == "x.pdf..bin"@
            &&& spec_saved_name(unknown, "x.pdf "@)
                == "x.pdf .bin"@
            // With the cleaning, a device name and a blank one.
            &&& spec_saved_name(known(MimeKey::Png), "what?.png"@) == "what_.png"@
            &&& spec_saved_name(known(MimeKey::Text), "NUL.txt"@) == "_NUL.txt"@
            &&& spec_saved_name(unknown, "x.lnk"@) == "x.lnk.bin"@
            &&& spec_saved_name(unknown, " . "@) == "file.bin"@
        }),
{
}

/// AT-33, without the search for the last full stop. A name that is a stem,
/// a full stop and then characters that are none has those characters for
/// its extension, and none when the stem is empty; a name without a full
/// stop has none.
pub proof fn lemma_at33_what_a_names_extension_is(stem: Seq<char>, ext: Seq<char>)
    ensures
        (forall|k: int| 0 <= k < ext.len() ==> #[trigger] ext[k] != '.') ==> {
            &&& spec_name_extension(ext) == Seq::<char>::empty()
            &&& spec_name_extension((stem + seq!['.']) + ext) == if stem.len() > 0 {
                ext
            } else {
                Seq::<char>::empty()
            }
        },
{
}

/// AT-33 in values. The last extension of several counts; a name that only
/// begins with a full stop, ends in one or has none has no extension; a
/// space belongs to it. Small and capital ASCII letters are one, and no
/// other character is taken for a letter: not the Kelvin sign for a `k`.
pub proof fn lemma_at33_extensions_in_values()
    ensures
        spec_name_extension(seq!['a', '.', 'p', 'n', 'g']) == seq!['p', 'n', 'g'],
        spec_name_extension(seq!['a', '.', 't', 'a', 'r', '.', 'g', 'z']) == seq!['g', 'z'],
        spec_name_extension(seq!['.', 'a', '.', 'g', 'z']) == seq!['g', 'z'],
        spec_name_extension(seq!['a', '.', 'g', 'z', ' ']) == seq!['g', 'z', ' '],
        spec_name_extension(seq!['.', 'g', 'z']) == Seq::<char>::empty(),
        spec_name_extension(seq!['a', '.', 'g', 'z', '.']) == Seq::<char>::empty(),
        spec_name_extension(seq!['g', 'z']) == Seq::<char>::empty(),
        spec_folded(seq!['J', 'p', 'G', '7', 'Z']) == seq!['j', 'p', 'g', '7', 'z'],
        spec_folded(seq!['m', '\u{212a}', 'v']) == seq!['m', '\u{212a}', 'v'],
        spec_folded(seq!['@', '[', '\u{c4}']) == seq!['@', '[', '\u{c4}'],
{
}

/// AT-34, AT-35. What the lists are made of. Each type is known by its own
/// extension, and `bin` is on the list of the further data; every extension
/// listed has one to eight characters, each a small ASCII letter or a digit;
/// and each stands on one list alone.
pub proof fn lemma_at34_the_lists_are_well_formed(a: MimeKey, b: MimeKey, ext: Seq<char>)
    ensures
        spec_type_extension(a, spec_extension(a)),
        spec_data_extension("bin"@),
        spec_listed(None, ext) ==> {
            &&& 1 <= ext.len() <= 8
            &&& forall|k: int|
                0 <= k < ext.len() ==> {
                    let c = #[trigger] ext[k];
                    ('a' <= c && c <= 'z') || ('0' <= c && c <= '9')
                }
        },
        spec_type_extension(a, ext) && spec_type_extension(b, ext) ==> a == b,
        spec_data_extension(ext) ==> !spec_type_extension(a, ext),
{
}

/// AT-34, AT-35 in values: every further extension of the types that are not
/// text, letter by letter, and some of text and of the further data.
pub proof fn lemma_at34_extensions_in_values()
    ensures
        spec_type_extension(MimeKey::Jpeg, seq!['j', 'p', 'e', 'g']),
        spec_type_extension(MimeKey::Jpeg, seq!['j', 'p', 'e']),
        spec_type_extension(MimeKey::Jpeg, seq!['j', 'f', 'i', 'f']),
        spec_type_extension(MimeKey::Png, seq!['a', 'p', 'n', 'g']),
        spec_type_extension(MimeKey::Heic, seq!['h', 'e', 'i', 'f']),
        spec_type_extension(MimeKey::Heic, seq!['h', 'i', 'f']),
        spec_type_extension(MimeKey::Mp4, seq!['m', '4', 'v']),
        spec_type_extension(MimeKey::Webm, seq!['w', 'e', 'b', 'a']),
        spec_type_extension(MimeKey::QuickTime, seq!['q', 't']),
        spec_type_extension(MimeKey::Ogg, seq!['o', 'g', 'a']),
        spec_type_extension(MimeKey::Ogg, seq!['o', 'g', 'v']),
        spec_type_extension(MimeKey::Ogg, seq!['o', 'p', 'u', 's']),
        spec_type_extension(MimeKey::M4a, seq!['m', '4', 'b']),
        spec_type_extension(MimeKey::Wav, seq!['w', 'a', 'v', 'e']),
        spec_type_extension(MimeKey::Pdf, seq!['a', 'i']),
        spec_type_extension(MimeKey::Zip, seq!['d', 'o', 'c', 'x']),
        spec_type_extension(MimeKey::Zip, seq!['x', 'l', 's', 'x']),
        spec_type_extension(MimeKey::Zip, seq!['p', 'p', 't', 'x']),
        spec_type_extension(MimeKey::Zip, seq!['o', 'd', 't']),
        spec_type_extension(MimeKey::Zip, seq!['o', 'd', 's']),
        spec_type_extension(MimeKey::Zip, seq!['o', 'd', 'p']),
        spec_type_extension(MimeKey::Zip, seq!['o', 'd', 'g']),
        spec_type_extension(MimeKey::Zip, seq!['e', 'p', 'u', 'b']),
        spec_type_extension(MimeKey::Zip, seq!['c', 'b', 'z']),
        spec_type_extension(MimeKey::Zip, seq!['3', 'm', 'f']),
        spec_type_extension(MimeKey::Text, seq!['m', 'd']),
        spec_type_extension(MimeKey::Text, seq!['c', 's', 'v']),
        spec_type_extension(MimeKey::Text, seq!['j', 's', 'o', 'n']),
        spec_type_extension(MimeKey::Text, seq!['y', 'a', 'm', 'l']),
        spec_type_extension(MimeKey::Text, seq!['s', 'r', 't']),
        spec_type_extension(MimeKey::Text, seq!['i', 'c', 's']),
        spec_type_extension(MimeKey::Text, seq!['r', 's']),
        spec_type_extension(MimeKey::Text, seq!['h']),
        spec_type_extension(MimeKey::Text, seq!['c', 'p', 'p']),
        spec_data_extension(seq!['d', 'o', 'c']),
        spec_data_extension(seq!['7', 'z']),
        spec_data_extension(seq!['r', 'a', 'r']),
        spec_data_extension(seq!['g', 'z']),
        spec_data_extension(seq!['t', 'a', 'r']),
        spec_data_extension(seq!['m', 'k', 'v']),
        spec_data_extension(seq!['a', 'v', 'i']),
        spec_data_extension(seq!['3', 'g', 'p']),
        spec_data_extension(seq!['3', 'g', '2']),
        spec_data_extension(seq!['b', 'm', 'p']),
        spec_data_extension(seq!['t', 'i', 'f', 'f']),
        spec_data_extension(seq!['t', 't', 'f']),
        spec_data_extension(seq!['s', 'q', 'l', 'i', 't', 'e']),
        spec_data_extension(seq!['g', 'p', 'g']),
{
}

/// AT-35. What is left out on purpose, whatever was sniffed: pages and
/// images a browser runs scripts in, scripts, programs and packages, disk
/// images, documents that carry macros, and names the shell interprets;
/// then, found when this was specified, other files the system runs, XML
/// under other names, and what fetches, without asking, from an address the
/// file names, as its main function: sound and video that can ask for a
/// licence, a map that loads what it links to, a torrent, and playlists.
pub proof fn lemma_at35_left_out_on_purpose(mime: Option<MimeKey>)
    ensures
        !spec_listed(mime, "html"@),
        !spec_listed(mime, "htm"@),
        !spec_listed(mime, "svg"@),
        !spec_listed(mime, "xml"@),
        !spec_listed(mime, "gpx"@),
        !spec_listed(mime, "ini"@),
        !spec_listed(mime, "js"@),
        !spec_listed(mime, "py"@),
        !spec_listed(mime, "sh"@),
        !spec_listed(mime, "bat"@),
        !spec_listed(mime, "cmd"@),
        !spec_listed(mime, "ps1"@),
        !spec_listed(mime, "rb"@),
        !spec_listed(mime, "ps"@),
        !spec_listed(mime, "eps"@),
        !spec_listed(mime, "iso"@),
        !spec_listed(mime, "img"@),
        !spec_listed(mime, "dmg"@),
        !spec_listed(mime, "jar"@),
        !spec_listed(mime, "apk"@),
        !spec_listed(mime, "docm"@),
        !spec_listed(mime, "xlsm"@),
        !spec_listed(mime, "exe"@),
        !spec_listed(mime, "scr"@),
        !spec_listed(mime, "com"@),
        !spec_listed(mime, "msi"@),
        !spec_listed(mime, "lnk"@),
        !spec_listed(mime, "url"@),
        !spec_listed(mime, "scf"@),
        !spec_listed(mime, "desktop"@),
        !spec_listed(mime, "pif"@),
        !spec_listed(mime, "website"@),
        !spec_listed(mime, "theme"@),
        !spec_listed(mime, "library-ms"@),
        !spec_listed(mime, "searchconnector-ms"@),
        !spec_listed(mime, "search-ms"@),
        !spec_listed(mime, "appref-ms"@),
        !spec_listed(mime, "webloc"@),
        !spec_listed(mime, "inetloc"@),
        !spec_listed(mime, "xhtml"@),
        !spec_listed(mime, "mht"@),
        !spec_listed(mime, "hta"@),
        !spec_listed(mime, "vbs"@),
        !spec_listed(mime, "wsf"@),
        !spec_listed(mime, "cpl"@),
        !spec_listed(mime, "reg"@),
        !spec_listed(mime, "chm"@),
        !spec_listed(mime, "command"@),
        !spec_listed(mime, "app"@),
        !spec_listed(mime, "pkg"@),
        !spec_listed(mime, "deb"@),
        !spec_listed(mime, "rpm"@),
        !spec_listed(mime, "appimage"@),
        !spec_listed(mime, "pptm"@),
        !spec_listed(mime, "vhd"@),
        !spec_listed(mime, "vhdx"@),
        !spec_listed(mime, "wma"@),
        !spec_listed(mime, "wmv"@),
        !spec_listed(mime, "asf"@),
        !spec_listed(mime, "asx"@),
        !spec_listed(mime, "kml"@),
        !spec_listed(mime, "kmz"@),
        !spec_listed(mime, "torrent"@),
        !spec_listed(mime, "m3u"@),
        !spec_listed(mime, "m3u8"@),
        !spec_listed(mime, "pls"@),
        // A text named as a video, which a player reads as a playlist.
        !spec_listed(Some(MimeKey::Text), "ts"@),
{
}

/// AT-37. Why no saved name is one the shell interprets: no name whose
/// extension is listed is, for anything sniffed. It ends in none of the
/// thirteen extensions, and in no dot or space that could hide one.
pub proof fn lemma_at37_no_listed_extension_is_interpreted(mime: Option<MimeKey>, name: Seq<char>)
    ensures
        spec_listed(mime, spec_folded(spec_name_extension(name))) ==> {
            &&& !spec_shell_interpreted(vstd::utf8::encode_utf8(name))
            &&& spec_trimmed(vstd::utf8::encode_utf8(name)) == vstd::utf8::encode_utf8(name)
        },
{
}

/// AT-38. A cut never turns an extension into another. A name whose
/// extension has at most 15 bytes, as every listed one has, has the same
/// extension after the cut. So where the cleaned name's extension is listed
/// for what was sniffed, the saved name has that extension, as it was
/// written, and nothing after it; where the name begins with a full stop, it
/// is the cut name and the type's own extension after it (AT-36).
pub proof fn lemma_at38_a_cut_keeps_the_extension(sniffed: Sniffed, offered: Seq<char>)
    ensures
        ({
            let ext = spec_name_extension(offered);
            0 < ext.len() && vstd::utf8::encode_utf8(ext).len() <= 15 ==> spec_name_extension(
                spec_cut(offered),
            ) == ext
        }),
        ({
            let cleaned = spec_cleaned(offered);
            let saved = spec_saved_name(sniffed, offered);
            spec_listed(sniffed.mime, spec_folded(spec_name_extension(cleaned))) ==> {
                &&& cleaned[0] != '.' ==> {
                    &&& saved == spec_unreserved(spec_cut(cleaned))
                    &&& spec_name_extension(saved) == spec_name_extension(cleaned)
                }
                &&& cleaned[0] == '.' ==> saved == (spec_cut(cleaned) + seq!['.'])
                    + spec_own_extension(sniffed.mime)
            }
        }),
{
}

/// AT-19. No saved name is one the shell interprets, whatever was sniffed
/// and whatever name was offered. The six extensions are compared in any
/// ASCII case and behind any dots and spaces at the end of the name.
pub proof fn lemma_at19_never_a_name_the_shell_interprets(sniffed: Sniffed, offered: Seq<char>)
    ensures
        !spec_shell_interpreted(vstd::utf8::encode_utf8(spec_saved_name(sniffed, offered))),
        dot_lnk() == seq![b'.', b'l', b'n', b'k'],
        dot_url() == seq![b'.', b'u', b'r', b'l'],
        dot_scf() == seq![b'.', b's', b'c', b'f'],
        dot_desktop() == seq![b'.', b'd', b'e', b's', b'k', b't', b'o', b'p'],
        dot_library_ms() == seq![b'.', b'l', b'i', b'b', b'r', b'a', b'r', b'y', b'-', b'm', b's'],
        dot_searchconnector_ms() == seq![
            b'.',
            b's',
            b'e',
            b'a',
            b'r',
            b'c',
            b'h',
            b'c',
            b'o',
            b'n',
            b'n',
            b'e',
            b'c',
            b't',
            b'o',
            b'r',
            b'-',
            b'm',
            b's',
        ],
        dot_pif() == seq![b'.', b'p', b'i', b'f'],
        dot_website() == seq![b'.', b'w', b'e', b'b', b's', b'i', b't', b'e'],
        dot_theme() == seq![b'.', b't', b'h', b'e', b'm', b'e'],
        dot_search_ms() == seq![b'.', b's', b'e', b'a', b'r', b'c', b'h', b'-', b'm', b's'],
        dot_appref_ms() == seq![b'.', b'a', b'p', b'p', b'r', b'e', b'f', b'-', b'm', b's'],
        dot_webloc() == seq![b'.', b'w', b'e', b'b', b'l', b'o', b'c'],
        dot_inetloc() == seq![b'.', b'i', b'n', b'e', b't', b'l', b'o', b'c'],
        forall|name: Seq<u8>| #[trigger]
            spec_shell_interpreted(name) <==> ends_folded(spec_trimmed(name), dot_lnk())
                || ends_folded(spec_trimmed(name), dot_url()) || ends_folded(
                spec_trimmed(name),
                dot_library_ms(),
            ) || ends_folded(spec_trimmed(name), dot_searchconnector_ms()) || ends_folded(
                spec_trimmed(name),
                dot_scf(),
            ) || ends_folded(spec_trimmed(name), dot_desktop()) || ends_folded(
                spec_trimmed(name),
                dot_pif(),
            ) || ends_folded(spec_trimmed(name), dot_website()) || ends_folded(
                spec_trimmed(name),
                dot_theme(),
            ) || ends_folded(spec_trimmed(name), dot_search_ms()) || ends_folded(
                spec_trimmed(name),
                dot_appref_ms(),
            ) || ends_folded(spec_trimmed(name), dot_webloc()) || ends_folded(
                spec_trimmed(name),
                dot_inetloc(),
            ),
{
    let cut = spec_cut(spec_cleaned(offered));
    if spec_trimmed(vstd::utf8::encode_utf8(cut)).len() == 0 {
        lemma_neutral(sniffed);
    } else {
        lemma_extended(sniffed, spec_unreserved(cut));
    }
}

/// Whether a byte is a lowercase ASCII letter or a digit: one that folding
/// leaves as it is, and neither a dot nor a space.
spec fn plain_byte(b: u8) -> bool {
    (0x61 <= b <= 0x7a) || (0x30 <= b <= 0x39)
}

/// Whether a name that ends in `tail` is safe by its last three bytes: all
/// three are plain; the last two end none of the extensions the shell
/// interprets but `.pif` (`nk`, `rl`, `ms`, `cf`, `op`, `te`, `me` and
/// `oc`); and the three are not `pif`. Two bytes do not tell `.pif` from
/// `.gif` and `.avif`, so the third is read.
spec fn safe_tail(tail: Seq<u8>) -> bool {
    &&& tail.len() >= 3
    &&& plain_byte(tail[tail.len() - 1])
    &&& plain_byte(tail[tail.len() - 2])
    &&& plain_byte(tail[tail.len() - 3])
    &&& !(tail[tail.len() - 2] == 0x6e && tail[tail.len() - 1] == 0x6b)
    &&& !(tail[tail.len() - 2] == 0x72 && tail[tail.len() - 1] == 0x6c)
    &&& !(tail[tail.len() - 2] == 0x6d && tail[tail.len() - 1] == 0x73)
    &&& !(tail[tail.len() - 2] == 0x63 && tail[tail.len() - 1] == 0x66)
    &&& !(tail[tail.len() - 2] == 0x6f && tail[tail.len() - 1] == 0x70)
    &&& !(tail[tail.len() - 2] == 0x74 && tail[tail.len() - 1] == 0x65)
    &&& !(tail[tail.len() - 2] == 0x6d && tail[tail.len() - 1] == 0x65)
    &&& !(tail[tail.len() - 2] == 0x6f && tail[tail.len() - 1] == 0x63)
    &&& !(tail[tail.len() - 3] == 0x70 && tail[tail.len() - 2] == 0x69 && tail[tail.len() - 1]
        == 0x66)
}

/// A name does not end in a word when its last byte or the one before it,
/// folded, differs from the word's.
proof fn lemma_does_not_end_in(name: Seq<u8>, word: Seq<u8>)
    requires
        2 <= word.len(),
        2 <= name.len(),
        fold(name[name.len() - 1]) != fold(word[word.len() - 1]) || fold(name[name.len() - 2])
            != fold(word[word.len() - 2]),
    ensures
        !ends_folded(name, word),
{
    crate::network::lemma_ends_folded(name, word);
    if name.len() >= word.len() {
        let sub = name.subrange(name.len() - word.len(), name.len() as int);
        crate::network::lemma_np1_comparison_is_ascii_case_insensitive(sub, word);
        assert(sub[word.len() - 1] == name[name.len() - 1]);
        assert(sub[word.len() - 2] == name[name.len() - 2]);
    }
}

/// A name does not end in a word when one of its last three bytes, folded,
/// differs from the word's.
proof fn lemma_does_not_end_in3(name: Seq<u8>, word: Seq<u8>)
    requires
        3 <= word.len(),
        3 <= name.len(),
        fold(name[name.len() - 1]) != fold(word[word.len() - 1]) || fold(name[name.len() - 2])
            != fold(word[word.len() - 2]) || fold(name[name.len() - 3]) != fold(
            word[word.len() - 3],
        ),
    ensures
        !ends_folded(name, word),
{
    crate::network::lemma_ends_folded(name, word);
    if name.len() >= word.len() {
        let sub = name.subrange(name.len() - word.len(), name.len() as int);
        crate::network::lemma_np1_comparison_is_ascii_case_insensitive(sub, word);
        assert(sub[word.len() - 1] == name[name.len() - 1]);
        assert(sub[word.len() - 2] == name[name.len() - 2]);
        assert(sub[word.len() - 3] == name[name.len() - 3]);
    }
}

/// A name that ends, in any ASCII case, in a safe tail is none the shell
/// interprets: it ends in no dot or space, so it is its own trimmed form,
/// and its last three bytes end none of the thirteen extensions.
proof fn lemma_tail_not_interpreted(name: Seq<u8>, tail: Seq<u8>)
    requires
        ends_folded(name, tail),
        safe_tail(tail),
    ensures
        !spec_shell_interpreted(name),
        spec_trimmed(name) == name,
        name.len() > 0,
{
    crate::network::lemma_ends_folded(name, tail);
    let sub = name.subrange(name.len() - tail.len(), name.len() as int);
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(sub, tail);
    assert(sub[tail.len() - 1] == name[name.len() - 1]);
    assert(sub[tail.len() - 2] == name[name.len() - 2]);
    assert(sub[tail.len() - 3] == name[name.len() - 3]);
    assert(spec_trimmed(name) == name);
    lemma_does_not_end_in(name, dot_lnk());
    lemma_does_not_end_in(name, dot_url());
    lemma_does_not_end_in(name, dot_scf());
    lemma_does_not_end_in(name, dot_desktop());
    lemma_does_not_end_in(name, dot_library_ms());
    lemma_does_not_end_in(name, dot_searchconnector_ms());
    lemma_does_not_end_in3(name, dot_pif());
    lemma_does_not_end_in(name, dot_website());
    lemma_does_not_end_in(name, dot_theme());
    lemma_does_not_end_in(name, dot_search_ms());
    lemma_does_not_end_in(name, dot_appref_ms());
    lemma_does_not_end_in(name, dot_webloc());
    lemma_does_not_end_in(name, dot_inetloc());
}

/// Bytes followed by a tail end in that tail.
proof fn lemma_ends_in_itself(head: Seq<u8>, tail: Seq<u8>)
    ensures
        ends_folded(head + tail, tail),
{
    crate::network::lemma_ends_folded(head + tail, tail);
    crate::network::lemma_np1_comparison_is_an_equivalence(tail, tail, tail);
    assert((head + tail).subrange(head.len() as int, (head + tail).len() as int) =~= tail);
}

/// The bytes of an offered name with a full stop and an extension appended
/// are the offered name's bytes, then the full stop and the extension's.
proof fn lemma_appended_extension(offered: Seq<char>, mime: MimeKey)
    ensures
        vstd::utf8::encode_utf8((offered + seq!['.']) + spec_extension(mime))
            == vstd::utf8::encode_utf8(offered) + spec_dot_extension(mime),
{
    assert((offered + seq!['.']) + spec_extension(mime) =~= offered + (seq!['.'] + spec_extension(
        mime,
    )));
    vstd::utf8::encode_utf8_concat(offered, seq!['.'] + spec_extension(mime));
}

/// A full stop and an extension of the allow-list are a safe tail.
proof fn lemma_dot_extension_tail(mime: MimeKey)
    ensures
        safe_tail(spec_dot_extension(mime)),
{
    match mime {
        MimeKey::Jpeg => reveal_strlit("jpg"),
        MimeKey::Png => reveal_strlit("png"),
        MimeKey::Gif => reveal_strlit("gif"),
        MimeKey::Webp => reveal_strlit("webp"),
        MimeKey::Heic => reveal_strlit("heic"),
        MimeKey::Avif => reveal_strlit("avif"),
        MimeKey::Mp4 => reveal_strlit("mp4"),
        MimeKey::Webm => reveal_strlit("webm"),
        MimeKey::QuickTime => reveal_strlit("mov"),
        MimeKey::Ogg => reveal_strlit("ogg"),
        MimeKey::Mp3 => reveal_strlit("mp3"),
        MimeKey::M4a => reveal_strlit("m4a"),
        MimeKey::Flac => reveal_strlit("flac"),
        MimeKey::Wav => reveal_strlit("wav"),
        MimeKey::Pdf => reveal_strlit("pdf"),
        MimeKey::Zip => reveal_strlit("zip"),
        MimeKey::Text => reveal_strlit("txt"),
    }
    let chars = seq!['.'] + spec_extension(mime);
    vstd::utf8::is_ascii_chars_encode_utf8(chars);
}

/// `.bin` is a safe tail.
proof fn lemma_bin_tail()
    ensures
        safe_tail(vstd::utf8::encode_utf8(".bin"@)),
{
    reveal_strlit(".bin");
    let chars = ".bin"@;
    vstd::utf8::is_ascii_chars_encode_utf8(chars);
}

/// No neutral name is one the shell interprets: each ends in a full stop
/// and an extension of the allow-list, or in `.bin`.
proof fn lemma_neutral_not_interpreted(sniffed: Sniffed)
    ensures
        !spec_shell_interpreted(vstd::utf8::encode_utf8(spec_neutral(sniffed))),
{
    match sniffed.mime {
        Some(mime) => {
            let stem = super::spec_stem(sniffed.stem);
            assert(spec_neutral(sniffed) =~= stem + (seq!['.'] + spec_extension(mime)));
            vstd::utf8::encode_utf8_concat(stem, seq!['.'] + spec_extension(mime));
            lemma_dot_extension_tail(mime);
            lemma_ends_in_itself(vstd::utf8::encode_utf8(stem), spec_dot_extension(mime));
            lemma_tail_not_interpreted(
                vstd::utf8::encode_utf8(spec_neutral(sniffed)),
                spec_dot_extension(mime),
            );
        },
        None => {
            reveal_strlit("file.bin");
            reveal_strlit("file");
            reveal_strlit(".bin");
            assert("file.bin"@ =~= "file"@ + ".bin"@);
            vstd::utf8::encode_utf8_concat("file"@, ".bin"@);
            lemma_bin_tail();
            lemma_ends_in_itself(
                vstd::utf8::encode_utf8("file"@),
                vstd::utf8::encode_utf8(".bin"@),
            );
            lemma_tail_not_interpreted(
                vstd::utf8::encode_utf8(spec_neutral(sniffed)),
                vstd::utf8::encode_utf8(".bin"@),
            );
        },
    }
}

/// AT-27, AT-39. Cleaning, said without `spec_cleaned`'s recursion. Which
/// characters stay is a list of code points. A cleaned name holds only
/// characters that stay, is never longer than the name, and is the name
/// when that held only such characters. Cleaning goes character by
/// character: two names cleaned and joined are the joined names cleaned,
/// and one character alone is left out, replaced by `_` or kept.
pub proof fn lemma_at27_cleaning(a: Seq<char>, b: Seq<char>, c: char)
    ensures
        spec_plain(c) <==> {
            &&& c != '/'
            &&& c != '\\'
            &&& c != ':'
            &&& c != '<'
            &&& c != '>'
            &&& c != '"'
            &&& c != '|'
            &&& c != '?'
            &&& c != '*'
            &&& c as u32 >= 0x20
            &&& !(0x7f <= c as u32 <= 0x9f)
            &&& !(0x202a <= c as u32 <= 0x202e)
            &&& !(0x2066 <= c as u32 <= 0x2069)
        },
        forall|k: int| 0 <= k < spec_cleaned(a).len() ==> spec_plain(#[trigger] spec_cleaned(a)[k]),
        spec_cleaned(a).len() <= a.len(),
        (forall|k: int| 0 <= k < a.len() ==> spec_plain(#[trigger] a[k])) ==> spec_cleaned(a) == a,
        spec_cleaned(a + b) == spec_cleaned(a) + spec_cleaned(b),
        (0x202a <= c as u32 <= 0x202e) || (0x2066 <= c as u32 <= 0x2069) ==> spec_cleaned(seq![c])
            == Seq::<char>::empty(),
        c == '/' || c == '\\' || c == ':' || (c as u32) < 0x20 || (0x7f <= c as u32 <= 0x9f)
            ==> spec_cleaned(seq![c]) == seq!['_'],
        c == '<' || c == '>' || c == '"' || c == '|' || c == '?' || c == '*' ==> spec_cleaned(
            seq![c],
        ) == seq!['_'],
        spec_plain(c) ==> spec_cleaned(seq![c]) == seq![c],
{
    lemma_cleaned(a);
    lemma_cleaned_concat(a, b);
    assert(seq![c].drop_last() =~= Seq::<char>::empty());
    assert(spec_cleaned(Seq::<char>::empty()) == Seq::<char>::empty());
    assert(Seq::<char>::empty().push('_') =~= seq!['_']);
    assert(Seq::<char>::empty().push(c) =~= seq![c]);
}

/// AT-27 and AT-39 in values. A path loses its separators, a stream name its
/// colon, a line break, a delete character and the six other characters
/// Windows refuses become `_`, a name written behind a
/// right-to-left override is read in the order it is stored in, and a
/// left-to-right mark, which reorders nothing by itself, stays.
pub proof fn lemma_at27_cleaning_in_values()
    ensures
        spec_cleaned(seq!['.', '.', '/', 'a', '\\', 'b']) == seq!['.', '.', '_', 'a', '_', 'b'],
        spec_cleaned(seq!['a', ':', 'b']) == seq!['a', '_', 'b'],
        spec_cleaned(seq!['a', '\n', 'b', '\u{7f}', '\u{85}']) == seq!['a', '_', 'b', '_', '_'],
        spec_cleaned(seq!['g', 'p', 'j', '\u{202e}', 'e', 'x', 'e']) == seq![
            'g',
            'p',
            'j',
            'e',
            'x',
            'e',
        ],
        spec_cleaned(seq!['\u{202a}', 'a', '\u{202c}', '\u{2066}', 'b', '\u{2069}']) == seq![
            'a',
            'b',
        ],
        spec_cleaned(seq!['a', '\u{200e}', ' ', '&', 'b']) == seq!['a', '\u{200e}', ' ', '&', 'b'],
        spec_cleaned(seq!['<', 'a', '>', '"', '|', '?', '*']) == seq![
            '_',
            'a',
            '_',
            '_',
            '_',
            '_',
            '_',
        ],
{
    reveal_with_fuel(spec_cleaned, 8);
}

/// AT-28 in values. The names Microsoft's "Naming Files, Paths, and
/// Namespaces" reserves are device names in any ASCII case, with an
/// extension or several and with spaces before the full stop; `COM0`,
/// `COM10`, a longer word and a name behind `_` are not.
pub proof fn lemma_at28_reserved_names_in_values()
    ensures
        spec_reserved(seq!['C', 'O', 'N']),
        spec_reserved(seq!['p', 'r', 'n']),
        spec_reserved(seq!['A', 'u', 'x']),
        spec_reserved(seq!['n', 'u', 'l', '.', 't', 'x', 't']),
        spec_reserved(seq!['N', 'U', 'L', '.', 't', 'a', 'r', '.', 'g', 'z']),
        spec_reserved(seq!['C', 'O', 'M', '1']),
        spec_reserved(seq!['c', 'o', 'm', '9', '.', 'p', 'n', 'g']),
        spec_reserved(seq!['L', 'p', 't', '5']),
        spec_reserved(seq!['C', 'O', 'M', '\u{b9}']),
        spec_reserved(seq!['L', 'P', 'T', '\u{b3}']),
        spec_reserved(seq!['C', 'O', 'N', ' ', '.', 't', 'x', 't']),
        spec_reserved(seq!['A', 'U', 'X', ' ', ' ']),
        !spec_reserved(seq!['C', 'O', 'M', '0']),
        !spec_reserved(seq!['C', 'O', 'M', '1', '0']),
        !spec_reserved(seq!['C', 'O', 'M']),
        !spec_reserved(seq!['C', 'O', 'N', '1']),
        !spec_reserved(seq!['C', 'O', 'N', 'S', 'O', 'L', 'E']),
        !spec_reserved(seq!['_', 'C', 'O', 'N']),
        !spec_reserved(seq![' ', 'C', 'O', 'N']),
        !spec_reserved(seq!['a', '.', 'C', 'O', 'N']),
        !spec_reserved(seq!['.', 'C', 'O', 'N']),
        !spec_reserved(Seq::<char>::empty()),
{
    reveal_with_fuel(spec_until_dot, 12);
    reveal_with_fuel(spec_without_end_spaces, 4);
}

/// AT-28. A name is kept from being a device name by a `_` before it, and
/// only then: what `spec_unreserved` gives is never reserved, is the name
/// when that was not, and is `_` and the name when it was. Whether a name
/// is reserved is read from what stands before its first full stop, so an
/// extension changes nothing: a name without a full stop is reserved
/// exactly when it is with a full stop and anything after it.
pub proof fn lemma_at28_unreserved(name: Seq<char>, extension: Seq<char>)
    ensures
        !spec_reserved(spec_unreserved(name)),
        !spec_reserved(name) ==> spec_unreserved(name) == name,
        spec_reserved(name) ==> spec_unreserved(name) == seq!['_'] + name,
        (forall|k: int| 0 <= k < name.len() ==> #[trigger] name[k] != '.') ==> (spec_reserved(name)
            <==> spec_reserved((name + seq!['.']) + extension)),
{
    if spec_reserved(name) {
        let u = seq!['_'] + name;
        assert(u[0] == '_');
        assert(u.drop_first() =~= name);
        lemma_wes_front(spec_until_dot(u));
    }
    if forall|k: int| 0 <= k < name.len() ==> #[trigger] name[k] != '.' {
        lemma_until_dot(name, name.len() as int);
        assert(name.subrange(0, name.len() as int) =~= name);
        assert((name + seq!['.']) + extension =~= name + (seq!['.'] + extension));
        lemma_until_dot_append(name, extension);
    }
}

/// AT-29. The cut, said of what it gives. A cut name has at most 240 bytes
/// of UTF-8. A name within that is not touched. A longer one ends in the
/// extension it keeps, begins as the name began, and is the longest such
/// name: no longer beginning of the name fits before that extension.
pub proof fn lemma_at29_the_cut(name: Seq<char>, longer: Seq<char>)
    ensures
        vstd::utf8::encode_utf8(spec_cut(name)).len() <= 240,
        vstd::utf8::encode_utf8(name).len() <= 240 ==> spec_cut(name) == name,
        vstd::utf8::encode_utf8(name).len() > 240 ==> ({
            let extension = spec_kept_extension(name);
            let cut = spec_cut(name);
            let stem = cut.len() - extension.len();
            &&& 0 <= stem < name.len() - extension.len()
            &&& cut.subrange(0, stem) == name.subrange(0, stem)
            &&& cut.subrange(stem, cut.len() as int) == extension
            &&& longer.is_prefix_of(name.subrange(0, name.len() - extension.len()))
                && vstd::utf8::encode_utf8(longer + extension).len() <= 240 ==> longer.len() <= stem
        }),
{
    lemma_at29_the_extension_kept(name);
    let ext = spec_kept_extension(name);
    let n = name.len() as int;
    let e = ext.len() as int;
    let stem_full = name.subrange(0, n - e);
    let budget = spec_cut_bytes() - vstd::utf8::encode_utf8(ext).len();
    assert(name =~= stem_full + ext);
    vstd::utf8::encode_utf8_concat(stem_full, ext);
    if vstd::utf8::encode_utf8(name).len() > 240 {
        let f = spec_fitted(stem_full, budget);
        lemma_fitted(stem_full, budget);
        vstd::utf8::encode_utf8_concat(f, ext);
        let cut = spec_cut(name);
        assert(cut == f + ext);
        if f.len() == stem_full.len() {
            assert(f =~= stem_full);
        }
        assert(cut.subrange(0, f.len() as int) =~= f);
        assert(stem_full.subrange(0, f.len() as int) =~= name.subrange(0, f.len() as int));
        assert(cut.subrange(f.len() as int, cut.len() as int) =~= ext);
        if longer.is_prefix_of(stem_full) && vstd::utf8::encode_utf8(longer + ext).len() <= 240
            && longer.len() > f.len() {
            let m = f.len() as int + 1;
            assert(longer.subrange(0, m) =~= stem_full.subrange(0, m));
            lemma_encode_split(longer, m);
            vstd::utf8::encode_utf8_concat(longer, ext);
        }
    }
}

/// AT-29. The extension a cut keeps, said without `spec_last_dot`: it is
/// empty, or it is the end of the name, begins with the name's last full
/// stop, holds no other, does not begin the name and has at most 16 bytes.
/// In values: `a.png` keeps `.png`, `a.tar.gz` keeps `.gz`, and a name
/// without a full stop or with its only one in front keeps nothing.
pub proof fn lemma_at29_the_extension_kept(name: Seq<char>)
    ensures
        ({
            let extension = spec_kept_extension(name);
            extension.len() > 0 ==> {
                &&& extension.len() < name.len()
                &&& extension == name.subrange(name.len() - extension.len(), name.len() as int)
                &&& extension[0] == '.'
                &&& forall|k: int| 1 <= k < extension.len() ==> #[trigger] extension[k] != '.'
                &&& vstd::utf8::encode_utf8(extension).len() <= 16
            }
        }),
        spec_kept_extension(seq!['a', '.', 'p', 'n', 'g']) == seq!['.', 'p', 'n', 'g'],
        spec_kept_extension(seq!['a', '.', 't', 'a', 'r', '.', 'g', 'z']) == seq!['.', 'g', 'z'],
        spec_kept_extension(seq!['a', 'b', 'c']) == Seq::<char>::empty(),
        spec_kept_extension(seq!['.', 'b', 'a', 's', 'h', 'r', 'c']) == Seq::<char>::empty(),
{
    lemma_last_dot(name);
    reveal_with_fuel(spec_last_dot, 8);
    let s1 = seq!['a', '.', 'p', 'n', 'g'];
    assert(spec_last_dot(s1) == Some(1int));
    assert(s1.subrange(1, 5) =~= seq!['.', 'p', 'n', 'g']);
    vstd::utf8::is_ascii_chars_encode_utf8(seq!['.', 'p', 'n', 'g']);
    let s2 = seq!['a', '.', 't', 'a', 'r', '.', 'g', 'z'];
    assert(spec_last_dot(s2) == Some(5int));
    assert(s2.subrange(5, 8) =~= seq!['.', 'g', 'z']);
    vstd::utf8::is_ascii_chars_encode_utf8(seq!['.', 'g', 'z']);
    assert(spec_last_dot(seq!['a', 'b', 'c']) is None);
    assert(spec_last_dot(seq!['.', 'b', 'a', 's', 'h', 'r', 'c']) == Some(0int));
}

/// The UTF-8 form of a character has one to four bytes, and that of a
/// name's first `at + 1` characters is that of its first `at` and then the
/// next character's.
proof fn lemma_encode_step(name: Seq<char>, at: int)
    requires
        0 <= at < name.len(),
    ensures
        vstd::utf8::encode_utf8(name.subrange(0, at + 1)) == vstd::utf8::encode_utf8(
            name.subrange(0, at),
        ) + vstd::utf8::encode_scalar(name[at] as u32),
        1 <= vstd::utf8::encode_scalar(name[at] as u32).len() <= 4,
{
    assert(name.subrange(0, at + 1) =~= name.subrange(0, at).push(name[at]));
    vstd::utf8::encode_utf8_push(name.subrange(0, at), name[at]);
}

/// The UTF-8 form of a name from character `at` on is that character's and
/// then the form of the rest.
proof fn lemma_encode_front(name: Seq<char>, at: int)
    requires
        0 <= at < name.len(),
    ensures
        vstd::utf8::encode_utf8(name.subrange(at, name.len() as int)) == vstd::utf8::encode_scalar(
            name[at] as u32,
        ) + vstd::utf8::encode_utf8(name.subrange(at + 1, name.len() as int)),
        1 <= vstd::utf8::encode_scalar(name[at] as u32).len() <= 4,
{
    assert(name.subrange(at, name.len() as int).drop_first() =~= name.subrange(
        at + 1,
        name.len() as int,
    ));
}

/// The UTF-8 form of a name is that of its first `at` characters and then
/// that of the rest; the first part has a byte when it has a character.
proof fn lemma_encode_split(name: Seq<char>, at: int)
    requires
        0 <= at <= name.len(),
    ensures
        vstd::utf8::encode_utf8(name) == vstd::utf8::encode_utf8(name.subrange(0, at))
            + vstd::utf8::encode_utf8(name.subrange(at, name.len() as int)),
        at > 0 ==> vstd::utf8::encode_utf8(name.subrange(0, at)).len() >= 1,
{
    assert(name =~= name.subrange(0, at) + name.subrange(at, name.len() as int));
    vstd::utf8::encode_utf8_concat(name.subrange(0, at), name.subrange(at, name.len() as int));
    if at > 0 {
        lemma_encode_front(name.subrange(0, at), 0);
        assert(name.subrange(0, at).subrange(0, at) =~= name.subrange(0, at));
    }
}

/// The place `spec_last_dot` gives is a full stop with none after it, and
/// a name it gives none for holds none.
proof fn lemma_last_dot(name: Seq<char>)
    ensures
        match spec_last_dot(name) {
            Some(at) => {
                &&& 0 <= at < name.len()
                &&& name[at] == '.'
                &&& forall|k: int| at < k < name.len() ==> #[trigger] name[k] != '.'
            },
            None => forall|k: int| 0 <= k < name.len() ==> #[trigger] name[k] != '.',
        },
    decreases name.len(),
{
    if name.len() > 0 && name.last() != '.' {
        let shorter = name.drop_last();
        lemma_last_dot(shorter);
        match spec_last_dot(shorter) {
            Some(at) => {
                assert forall|k: int| at < k < name.len() implies #[trigger] name[k] != '.' by {
                    if k < shorter.len() {
                        assert(shorter[k] == name[k]);
                    }
                }
            },
            None => {
                assert forall|k: int| 0 <= k < name.len() implies #[trigger] name[k] != '.' by {
                    if k < shorter.len() {
                        assert(shorter[k] == name[k]);
                    }
                }
            },
        }
    }
}

/// `spec_fitted` gives a beginning of the name whose UTF-8 form fits the
/// budget, and one character more would not fit.
proof fn lemma_fitted(stem: Seq<char>, budget: int)
    requires
        0 <= budget,
    ensures
        spec_fitted(stem, budget).len() <= stem.len(),
        spec_fitted(stem, budget) == stem.subrange(0, spec_fitted(stem, budget).len() as int),
        vstd::utf8::encode_utf8(spec_fitted(stem, budget)).len() <= budget,
        spec_fitted(stem, budget).len() < stem.len() ==> vstd::utf8::encode_utf8(
            stem.subrange(0, spec_fitted(stem, budget).len() as int + 1),
        ).len() > budget,
    decreases stem.len(),
{
    if stem.len() == 0 || vstd::utf8::encode_utf8(stem).len() <= budget {
        assert(stem.subrange(0, stem.len() as int) =~= stem);
    } else {
        let shorter = stem.drop_last();
        lemma_fitted(shorter, budget);
        let r = spec_fitted(shorter, budget);
        assert(shorter.subrange(0, r.len() as int) =~= stem.subrange(0, r.len() as int));
        if r.len() < shorter.len() {
            assert(shorter.subrange(0, r.len() as int + 1) =~= stem.subrange(
                0,
                r.len() as int + 1,
            ));
        } else {
            assert(stem.subrange(0, r.len() as int + 1) =~= stem);
        }
    }
}

/// A greedy count from the front gives what `spec_fitted` keeps: when the
/// first `keep` characters fit and one more would not, `spec_fitted` keeps
/// the first `keep` of any longer beginning.
proof fn lemma_fitted_greedy(stem: Seq<char>, budget: int, keep: int, end: int)
    requires
        0 <= keep <= end <= stem.len(),
        vstd::utf8::encode_utf8(stem.subrange(0, keep)).len() <= budget,
        keep < end ==> vstd::utf8::encode_utf8(stem.subrange(0, keep + 1)).len() > budget,
    ensures
        spec_fitted(stem.subrange(0, end), budget) == stem.subrange(0, keep),
    decreases end,
{
    if end > keep {
        let head = stem.subrange(0, end);
        lemma_encode_split(head, keep + 1);
        assert(head.subrange(0, keep + 1) =~= stem.subrange(0, keep + 1));
        assert(head.drop_last() =~= stem.subrange(0, end - 1));
        lemma_fitted_greedy(stem, budget, keep, end - 1);
    }
}

/// What stands before the first full stop, when that is at `dot` (or the
/// name has none and `dot` is its length).
proof fn lemma_until_dot(name: Seq<char>, dot: int)
    requires
        0 <= dot <= name.len(),
        forall|k: int| 0 <= k < dot ==> #[trigger] name[k] != '.',
        dot == name.len() || name[dot] == '.',
    ensures
        spec_until_dot(name) == name.subrange(0, dot),
    decreases name.len(),
{
    if name.len() > 0 && name[0] != '.' {
        assert(dot > 0);
        lemma_until_dot(name.drop_first(), dot - 1);
        assert(seq![name[0]] + name.drop_first().subrange(0, dot - 1) =~= name.subrange(0, dot));
    }
}

/// A full stop and anything after a name leave what stands before its first
/// full stop as it was.
proof fn lemma_until_dot_append(name: Seq<char>, rest: Seq<char>)
    ensures
        spec_until_dot(name + (seq!['.'] + rest)) == spec_until_dot(name),
    decreases name.len(),
{
    let tail = seq!['.'] + rest;
    if name.len() == 0 {
        assert(name + tail =~= tail);
    } else {
        assert((name + tail)[0] == name[0]);
        if name[0] != '.' {
            assert((name + tail).drop_first() =~= name.drop_first() + tail);
            lemma_until_dot_append(name.drop_first(), rest);
        }
    }
}

/// A name without the spaces it ends in, when those begin at `end`.
proof fn lemma_without_end_spaces(name: Seq<char>, end: int)
    requires
        0 <= end <= name.len(),
        forall|k: int| end <= k < name.len() ==> #[trigger] name[k] == ' ',
        end == 0 || name[end - 1] != ' ',
    ensures
        spec_without_end_spaces(name) == name.subrange(0, end),
    decreases name.len(),
{
    if name.len() > end {
        assert(name.last() == ' ');
        lemma_without_end_spaces(name.drop_last(), end);
        assert(name.drop_last().subrange(0, end) =~= name.subrange(0, end));
    } else {
        assert(name.subrange(0, end) =~= name);
    }
}

/// The base of a name whose first full stop is at `dot` and whose spaces
/// before it begin at `end`.
proof fn lemma_base(name: Seq<char>, dot: int, end: int)
    requires
        0 <= end <= dot <= name.len(),
        forall|k: int| 0 <= k < dot ==> #[trigger] name[k] != '.',
        dot == name.len() || name[dot] == '.',
        forall|k: int| end <= k < dot ==> #[trigger] name[k] == ' ',
        end == 0 || name[end - 1] != ' ',
    ensures
        spec_base(name) == name.subrange(0, end),
{
    lemma_until_dot(name, dot);
    let head = name.subrange(0, dot);
    lemma_without_end_spaces(head, end);
    assert(head.subrange(0, end) =~= name.subrange(0, end));
}

/// A name that begins with a character other than a space keeps it when
/// the spaces it ends in are taken off.
proof fn lemma_wes_front(name: Seq<char>)
    ensures
        name.len() > 0 && name[0] != ' ' ==> spec_without_end_spaces(name).len() > 0
            && spec_without_end_spaces(name)[0] == name[0],
    decreases name.len(),
{
    if name.len() > 0 && name[0] != ' ' && name.last() == ' ' {
        lemma_wes_front(name.drop_last());
    }
}

/// AT-27's clauses over one name: every character of a cleaned name stays,
/// it is never longer, and a name of characters that stay is its own
/// cleaned form.
proof fn lemma_cleaned(name: Seq<char>)
    ensures
        forall|k: int|
            0 <= k < spec_cleaned(name).len() ==> spec_plain(#[trigger] spec_cleaned(name)[k]),
        spec_cleaned(name).len() <= name.len(),
        (forall|k: int| 0 <= k < name.len() ==> spec_plain(#[trigger] name[k])) ==> spec_cleaned(
            name,
        ) == name,
    decreases name.len(),
{
    if name.len() > 0 {
        let shorter = name.drop_last();
        lemma_cleaned(shorter);
        assert(spec_plain('_'));
        if forall|k: int| 0 <= k < name.len() ==> spec_plain(#[trigger] name[k]) {
            assert forall|k: int| 0 <= k < shorter.len() implies spec_plain(
                #[trigger] shorter[k],
            ) by {
                assert(shorter[k] == name[k]);
            }
            assert(spec_plain(name[name.len() - 1]));
            assert(shorter.push(name.last()) =~= name);
        }
    }
}

/// Cleaning goes character by character: two names cleaned and joined are
/// the joined names cleaned.
proof fn lemma_cleaned_concat(a: Seq<char>, b: Seq<char>)
    ensures
        spec_cleaned(a + b) == spec_cleaned(a) + spec_cleaned(b),
    decreases b.len(),
{
    if b.len() == 0 {
        assert(a + b =~= a);
        assert(spec_cleaned(a) + spec_cleaned(b) =~= spec_cleaned(a));
    } else {
        let shorter = b.drop_last();
        let c = b.last();
        assert((a + b).drop_last() =~= a + shorter);
        assert((a + b).last() == c);
        lemma_cleaned_concat(a, shorter);
        assert((spec_cleaned(a) + spec_cleaned(shorter)).push('_') =~= spec_cleaned(a)
            + spec_cleaned(shorter).push('_'));
        assert((spec_cleaned(a) + spec_cleaned(shorter)).push(c) =~= spec_cleaned(a) + spec_cleaned(
            shorter,
        ).push(c));
    }
}

/// Without the dots and spaces it ends in, a name that ends in bytes that
/// are not all dots and spaces is what stands before them and those bytes
/// so trimmed.
proof fn lemma_trimmed_concat(head: Seq<u8>, tail: Seq<u8>)
    requires
        spec_trimmed(tail).len() > 0,
    ensures
        spec_trimmed(head + tail) == head + spec_trimmed(tail),
    decreases tail.len(),
{
    assert(tail.len() > 0);
    assert((head + tail).last() == tail.last());
    if tail.last() == 0x2eu8 || tail.last() == 0x20u8 {
        assert((head + tail).drop_last() =~= head + tail.drop_last());
        lemma_trimmed_concat(head, tail.drop_last());
    }
}

/// The characters of a type's extension stay in a name, none is a full
/// stop, there are at most four, and with a full stop before them they are
/// ASCII.
proof fn lemma_extension_chars(mime: MimeKey)
    ensures
        forall|k: int|
            0 <= k < spec_extension(mime).len() ==> spec_plain(#[trigger] spec_extension(mime)[k])
                && spec_extension(mime)[k] != '.',
        spec_extension(mime).len() <= 4,
        vstd::utf8::is_ascii_chars(seq!['.'] + spec_extension(mime)),
{
    match mime {
        MimeKey::Jpeg => reveal_strlit("jpg"),
        MimeKey::Png => reveal_strlit("png"),
        MimeKey::Gif => reveal_strlit("gif"),
        MimeKey::Webp => reveal_strlit("webp"),
        MimeKey::Heic => reveal_strlit("heic"),
        MimeKey::Avif => reveal_strlit("avif"),
        MimeKey::Mp4 => reveal_strlit("mp4"),
        MimeKey::Webm => reveal_strlit("webm"),
        MimeKey::QuickTime => reveal_strlit("mov"),
        MimeKey::Ogg => reveal_strlit("ogg"),
        MimeKey::Mp3 => reveal_strlit("mp3"),
        MimeKey::M4a => reveal_strlit("m4a"),
        MimeKey::Flac => reveal_strlit("flac"),
        MimeKey::Wav => reveal_strlit("wav"),
        MimeKey::Pdf => reveal_strlit("pdf"),
        MimeKey::Zip => reveal_strlit("zip"),
        MimeKey::Text => reveal_strlit("txt"),
    }
}

/// A name that kept its extension or got one after it: it begins with the
/// name, and is it, which it is not when the name begins with a full stop,
/// or it with a full stop and the type's own extension. Its extension is
/// listed, it is none the shell interprets, adds only characters that stay
/// and at most five bytes, is a device name exactly when the name is, and is
/// not blank when the name is not.
proof fn lemma_extended(sniffed: Sniffed, name: Seq<char>)
    ensures
        ({
            let extended = spec_extended(sniffed, name);
            let bytes = vstd::utf8::encode_utf8(name);
            &&& name.is_prefix_of(extended)
            &&& extended == name || extended == (name + seq!['.']) + spec_own_extension(
                sniffed.mime,
            )
            &&& name.len() > 0 && name[0] == '.' ==> extended != name
            &&& name.len() > 0 ==> spec_listed(
                sniffed.mime,
                spec_folded(spec_name_extension(extended)),
            )
            &&& !spec_shell_interpreted(vstd::utf8::encode_utf8(extended))
            &&& (forall|k: int| 0 <= k < name.len() ==> spec_plain(#[trigger] name[k])) ==> forall|
                k: int,
            |
                0 <= k < extended.len() ==> spec_plain(#[trigger] extended[k])
            &&& spec_reserved(extended) == spec_reserved(name)
            &&& vstd::utf8::encode_utf8(extended).len() <= bytes.len() + 5
            &&& spec_trimmed(bytes).len() > 0 ==> spec_trimmed(
                vstd::utf8::encode_utf8(extended),
            ).len() > 0
        }),
{
}

/// What a stem's base is: the stem itself, which has no full stop and ends
/// in no space.
proof fn lemma_stem_base(stem: super::Stem, rest: Seq<char>)
    ensures
        spec_base(super::spec_stem(stem) + (seq!['.'] + rest)) == super::spec_stem(stem),
        !spec_reserved(super::spec_stem(stem) + (seq!['.'] + rest)),
{
    let word = super::spec_stem(stem);
    match stem {
        super::Stem::Image => reveal_strlit("image"),
        super::Stem::Video => reveal_strlit("video"),
        super::Stem::Audio => reveal_strlit("audio"),
        super::Stem::VoiceMessage => reveal_strlit("voice-message"),
        super::Stem::File => reveal_strlit("file"),
    }
    lemma_until_dot_append(word, rest);
    lemma_until_dot(word, word.len() as int);
    lemma_without_end_spaces(word, word.len() as int);
    assert(word.subrange(0, word.len() as int) =~= word);
}

/// The neutral name of a sniffed type is clean: its characters stay, it is
/// no device name, it has at most 18 bytes, it is not blank, the shell does
/// not interpret it, and its extension is listed for what was sniffed.
proof fn lemma_neutral(sniffed: Sniffed)
    ensures
        ({
            let neutral = spec_neutral(sniffed);
            let bytes = vstd::utf8::encode_utf8(neutral);
            &&& forall|k: int| 0 <= k < neutral.len() ==> spec_plain(#[trigger] neutral[k])
            &&& !spec_reserved(neutral)
            &&& bytes.len() <= 18
            &&& spec_trimmed(bytes).len() > 0
            &&& !spec_shell_interpreted(bytes)
            &&& spec_listed(sniffed.mime, spec_folded(spec_name_extension(neutral)))
        }),
{
    let neutral = spec_neutral(sniffed);
    super::lemma_at1_names_are_few_and_plain(sniffed);
    lemma_neutral_not_interpreted(sniffed);
    assert(vstd::utf8::is_ascii_chars(neutral));
    vstd::utf8::is_ascii_chars_encode_utf8(neutral);
    match sniffed.mime {
        Some(mime) => {
            let stem = super::spec_stem(sniffed.stem);
            assert(neutral =~= stem + (seq!['.'] + spec_extension(mime)));
            vstd::utf8::encode_utf8_concat(stem, seq!['.'] + spec_extension(mime));
            lemma_dot_extension_tail(mime);
            lemma_ends_in_itself(vstd::utf8::encode_utf8(stem), spec_dot_extension(mime));
            lemma_tail_not_interpreted(vstd::utf8::encode_utf8(neutral), spec_dot_extension(mime));
            lemma_stem_base(sniffed.stem, spec_extension(mime));
        },
        None => {
            reveal_strlit("file.bin");
            reveal_strlit("file");
            reveal_strlit(".bin");
            reveal_strlit("bin");
            assert("file.bin"@ =~= "file"@ + ".bin"@);
            vstd::utf8::encode_utf8_concat("file"@, ".bin"@);
            lemma_bin_tail();
            lemma_ends_in_itself(
                vstd::utf8::encode_utf8("file"@),
                vstd::utf8::encode_utf8(".bin"@),
            );
            lemma_tail_not_interpreted(
                vstd::utf8::encode_utf8(neutral),
                vstd::utf8::encode_utf8(".bin"@),
            );
            assert("file.bin"@ =~= super::spec_stem(super::Stem::File) + (seq!['.'] + "bin"@));
            lemma_stem_base(super::Stem::File, "bin"@);
        },
    }
}

/// The characters of a cut name are characters of the name: when every
/// character of the name stays, every one of the cut name does.
proof fn lemma_cut_chars(name: Seq<char>)
    requires
        forall|k: int| 0 <= k < name.len() ==> spec_plain(#[trigger] name[k]),
    ensures
        forall|k: int| 0 <= k < spec_cut(name).len() ==> spec_plain(#[trigger] spec_cut(name)[k]),
{
    lemma_at29_the_cut(name, Seq::<char>::empty());
    if vstd::utf8::encode_utf8(name).len() > 240 {
        lemma_at29_the_extension_kept(name);
        let ext = spec_kept_extension(name);
        let cut = spec_cut(name);
        let stem = cut.len() - ext.len();
        assert forall|k: int| 0 <= k < cut.len() implies spec_plain(#[trigger] cut[k]) by {
            if k < stem {
                assert(cut.subrange(0, stem)[k] == cut[k]);
                assert(name.subrange(0, stem)[k] == name[k]);
            } else {
                assert(cut.subrange(stem, cut.len() as int)[k - stem] == cut[k]);
                assert(ext[k - stem] == name[name.len() - ext.len() + k - stem]);
            }
        }
    }
}

/// The name kept from the offered one, cleaned, cut and kept from being a
/// device name: its characters stay, it is no device name, it has at most
/// 241 bytes, and it is not blank when the cut name is not.
proof fn lemma_kept_name(offered: Seq<char>)
    ensures
        ({
            let cut = spec_cut(spec_cleaned(offered));
            let kept = spec_unreserved(cut);
            &&& forall|k: int| 0 <= k < kept.len() ==> spec_plain(#[trigger] kept[k])
            &&& !spec_reserved(kept)
            &&& vstd::utf8::encode_utf8(kept).len() <= 241
            &&& spec_trimmed(vstd::utf8::encode_utf8(cut)).len() > 0 ==> spec_trimmed(
                vstd::utf8::encode_utf8(kept),
            ).len() > 0
        }),
{
    let cleaned = spec_cleaned(offered);
    let cut = spec_cut(cleaned);
    lemma_cleaned(offered);
    lemma_cut_chars(cleaned);
    lemma_at29_the_cut(cleaned, Seq::<char>::empty());
    lemma_at28_unreserved(cut, Seq::<char>::empty());
    if spec_reserved(cut) {
        let kept = seq!['_'] + cut;
        vstd::utf8::encode_utf8_concat(seq!['_'], cut);
        vstd::utf8::is_ascii_chars_encode_utf8(seq!['_']);
        assert(spec_plain('_'));
        assert forall|k: int| 0 <= k < kept.len() implies spec_plain(#[trigger] kept[k]) by {
            if k > 0 {
                assert(kept[k] == cut[k - 1]);
            }
        }
        if spec_trimmed(vstd::utf8::encode_utf8(cut)).len() > 0 {
            lemma_trimmed_concat(vstd::utf8::encode_utf8(seq!['_']), vstd::utf8::encode_utf8(cut));
        }
    }
}

/// The saved name is clean: it is not empty or blank, its characters stay,
/// it is no device name, and it has at most 255 bytes.
proof fn lemma_saved_name_is_clean(sniffed: Sniffed, offered: Seq<char>)
    ensures
        ({
            let saved = spec_saved_name(sniffed, offered);
            &&& saved.len() > 0
            &&& spec_trimmed(vstd::utf8::encode_utf8(saved)).len() > 0
            &&& forall|k: int| 0 <= k < saved.len() ==> spec_plain(#[trigger] saved[k])
            &&& !spec_reserved(saved)
            &&& vstd::utf8::encode_utf8(saved).len() <= 255
        }),
{
    let cut = spec_cut(spec_cleaned(offered));
    let saved = spec_saved_name(sniffed, offered);
    if spec_trimmed(vstd::utf8::encode_utf8(cut)).len() == 0 {
        lemma_neutral(sniffed);
    } else {
        lemma_kept_name(offered);
        lemma_extended(sniffed, spec_unreserved(cut));
    }
    if saved.len() == 0 {
        assert(vstd::utf8::encode_utf8(saved) =~= Seq::<u8>::empty());
    }
}

} // verus!
