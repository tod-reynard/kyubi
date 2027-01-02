// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The saved-file name: what the save dialog offers for a file someone sent.
//!
//! Component 17 of [verification.md](../../../../docs/verification.md),
//! properties AT-18, AT-19, AT-26 to AT-29 and AT-33 to AT-41. The sender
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
//! name of Windows, and has at most 255 bytes. It never begins with a space:
//! Windows' save dialog drops one there, so ` .bashrc` and ` NUL.txt` would
//! come out as the names the other rules keep away. And it holds no percent
//! sign: that dialog puts an environment variable's value in the place of its
//! name between two, so `%APPDATA%.txt` would be saved outside the folder it
//! shows.
//!
//! Extensions are compared ASCII case-insensitively, as the file systems
//! kyubi runs on compare them, and kept as they were written.
#![expect(
    clippy::manual_range_contains,
    reason = "the comparisons are the code-point ranges, written as their spec functions write them"
)]
#[cfg(verus_only)]
use super::svg::ends_in_svg;
use super::{MimeKey, Sniffed, extension, neutral_name};
#[cfg(verus_only)]
use super::{spec_extension, spec_neutral};
use crate::network::utf8;
#[cfg(verus_only)]
use crate::network::{ends_folded, fold};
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

/// AT-27. Whether a character is a bidirectional override, embedding or
/// isolate control: U+202A to U+202E and U+2066 to U+2069. A name that
/// holds one can be drawn in another order than it is stored in, so that
/// `gpj.exe` behind a right-to-left override reads as ending in `.jpg`.
pub closed spec fn spec_bidi(c: char) -> bool {
    (0x202a <= c as u32 <= 0x202e) || (0x2066 <= c as u32 <= 0x2069)
}

/// AT-27, AT-39, AT-41. Whether a character is replaced in a saved name: a
/// path separator (`/`, `\`), the colon, which separates a drive and a stream
/// from a name on Windows, the control characters, U+0000 to U+001F and
/// U+007F to U+009F, since D300 the six other characters Windows refuses in a
/// name (`spec_refused`), and the percent sign, between two of which Windows'
/// save dialog reads the name of an environment variable (AT-41).
pub closed spec fn spec_replaced(c: char) -> bool {
    c == '/' || c == '\\' || c == ':' || c == '%' || spec_refused(c) || (c as u32) < 0x20 || (0x7f
        <= c as u32 <= 0x9f)
}

/// AT-39. Whether a character is one Windows refuses in a name besides the
/// separators, the colon and the control characters: `<`, `>`, `"`, `|`,
/// `?` and `*`.
pub closed spec fn spec_refused(c: char) -> bool {
    c == '<' || c == '>' || c == '"' || c == '|' || c == '?' || c == '*'
}

/// AT-27. Whether a character stays in a saved name as it is: it is neither
/// removed nor replaced. A space is such a character, though one that nothing
/// stands before is left out (AT-40).
pub closed spec fn spec_plain(c: char) -> bool {
    !spec_bidi(c) && !spec_replaced(c)
}

/// AT-27, AT-40, AT-41. A name cleaned, character by character and in order: a
/// bidirectional control is left out, and so is a space (U+0020) with nothing
/// before it in the cleaned name; a separator, a control character, another
/// character Windows refuses or a percent sign (AT-41) becomes `_`, and every
/// other character stays.
pub closed spec fn spec_cleaned(name: Seq<char>) -> Seq<char>
    decreases name.len(),
{
    if name.len() == 0 {
        name
    } else {
        let before = spec_cleaned(name.drop_last());
        let c = name.last();
        if spec_bidi(c) || (c == ' ' && before.len() == 0) {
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
        // AT-68. An SVG is a text here.
        MimeKey::Text | MimeKey::Svg => spec_written_extension(ext) || spec_source_extension(ext),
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
/// own, or `bin` for a type without an entry. An SVG gets a text's (AT-68).
pub closed spec fn spec_own_extension(mime: Option<MimeKey>) -> Seq<char> {
    match mime {
        Some(MimeKey::Svg) => spec_extension(MimeKey::Text),
        Some(mime) => spec_extension(mime),
        None => "bin"@,
    }
}

/// AT-68. What a file is saved as that was sniffed so: an SVG as a text, and
/// any other type as itself. A browser runs what an SVG holds (D300), and no
/// received file is sniffed as one.
pub open spec fn spec_taken_for(sniffed: Sniffed) -> Sniffed {
    match sniffed.mime {
        Some(MimeKey::Svg) => Sniffed { stem: sniffed.stem, mime: Some(MimeKey::Text) },
        _ => sniffed,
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

/// AT-18, AT-26 to AT-29 and AT-33 to AT-41. The name the save dialog
/// pre-fills, in this order. The offered name is cleaned (AT-27, AT-39 to
/// AT-41) and cut (AT-29). A name that is then empty once its trailing dots
/// and spaces are gone gives the neutral name of the sniffed type (AT-1), of a
/// text for an SVG (AT-68). Any other is kept from being a reserved device
/// name (AT-28), and keeps its extension or gets one after it (AT-36).
pub closed spec fn spec_saved_name(sniffed: Sniffed, offered: Seq<char>) -> Seq<char> {
    let cut = spec_cut(spec_cleaned(offered));
    if spec_trimmed(vstd::utf8::encode_utf8(cut)).len() == 0 {
        spec_neutral(spec_taken_for(sniffed))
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

/// Whether a character is a bidirectional control (AT-27), which can have text
/// drawn in another order than it is stored in. The directional marks, U+200E,
/// U+200F and U+061C, are not among them.
///
/// Public so that the shell can leave these out of other text it shows from a
/// sender's file (D580). AT-8: no precondition, never panics.
pub fn is_bidi(c: char) -> (r: bool)
    ensures
        r == spec_bidi(c),
        r <==> (0x202a <= c as u32 <= 0x202e) || (0x2066 <= c as u32 <= 0x2069),
{
    let u = c as u32;
    (0x202a <= u && u <= 0x202e) || (0x2066 <= u && u <= 0x2069)
}

/// Whether a character is replaced by `_` (AT-27, AT-39, AT-41).
fn is_replaced(c: char) -> (r: bool)
    ensures
        r == spec_replaced(c),
{
    let u = c as u32;
    c == '/' || c == '\\' || c == ':' || c == '<' || c == '>' || c == '"' || c == '|' || c == '?'
        || c == '*' || c == '%' || u < 0x20 || (0x7f <= u && u <= 0x9f)
}

/// The offered name cleaned, character by character (AT-27, AT-40, AT-41).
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
        if is_bidi(c) || (c == ' ' && chars.is_empty()) {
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

/// Whether a sniffed type is known by an extension given in small letters
/// (AT-34).
fn type_extension(mime: MimeKey, ext: &str) -> (r: bool)
    ensures
        r == spec_type_extension(mime, ext@),
{
    match mime {
        MimeKey::Jpeg => ext == "jpg" || ext == "jpeg" || ext == "jpe" || ext == "jfif",
        MimeKey::Png => ext == "png" || ext == "apng",
        MimeKey::Gif => ext == "gif",
        MimeKey::Webp => ext == "webp",
        MimeKey::Heic => ext == "heic" || ext == "heif" || ext == "hif",
        MimeKey::Avif => ext == "avif",
        MimeKey::Mp4 => ext == "mp4" || ext == "m4v",
        MimeKey::Webm => ext == "webm" || ext == "weba",
        MimeKey::QuickTime => ext == "mov" || ext == "qt",
        MimeKey::Ogg => ext == "ogg" || ext == "oga" || ext == "ogv" || ext == "opus",
        MimeKey::Mp3 => ext == "mp3",
        MimeKey::M4a => ext == "m4a" || ext == "m4b",
        MimeKey::Flac => ext == "flac",
        MimeKey::Wav => ext == "wav" || ext == "wave",
        MimeKey::Pdf => ext == "pdf" || ext == "ai",
        MimeKey::Zip => ext == "zip" || ext == "docx" || ext == "xlsx" || ext == "pptx" || ext
            == "odt" || ext == "ods" || ext == "odp" || ext == "odg" || ext == "epub" || ext
            == "cbz" || ext == "3mf",
        MimeKey::Text | MimeKey::Svg => written_extension(ext) || source_extension(ext),
    }
}

/// Whether an extension is one of text that is no program's source (AT-34).
fn written_extension(ext: &str) -> (r: bool)
    ensures
        r == spec_written_extension(ext@),
{
    ext == "txt" || ext == "md" || ext == "markdown" || ext == "csv" || ext == "tsv" || ext == "log"
        || ext == "json" || ext == "jsonl" || ext == "yaml" || ext == "yml" || ext == "toml" || ext
        == "cfg" || ext == "conf" || ext == "srt" || ext == "vtt" || ext == "ics" || ext == "vcf"
        || ext == "tex" || ext == "bib" || ext == "diff" || ext == "patch" || ext == "asc" || ext
        == "rtf"
}

/// Whether an extension is one of source text (AT-34).
fn source_extension(ext: &str) -> (r: bool)
    ensures
        r == spec_source_extension(ext@),
{
    ext == "rs" || ext == "c" || ext == "h" || ext == "cpp" || ext == "hpp" || ext == "cc" || ext
        == "go" || ext == "java" || ext == "kt" || ext == "swift" || ext == "css" || ext == "sql"
        || ext == "obj" || ext == "stl"
}

/// Whether an extension is one of bare data, documents and archives (AT-35).
fn packed_extension(ext: &str) -> (r: bool)
    ensures
        r == spec_packed_extension(ext@),
{
    ext == "bin" || ext == "dat" || ext == "doc" || ext == "xls" || ext == "ppt" || ext == "7z"
        || ext == "rar" || ext == "gz" || ext == "tgz" || ext == "bz2" || ext == "xz" || ext
        == "zst" || ext == "tar" || ext == "lz4"
}

/// Whether an extension is one of further video, sound and images (AT-35).
fn recorded_extension(ext: &str) -> (r: bool)
    ensures
        r == spec_recorded_extension(ext@),
{
    ext == "mkv" || ext == "avi" || ext == "flv" || ext == "mpg" || ext == "mpeg" || ext == "m2ts"
        || ext == "3gp" || ext == "3g2" || ext == "ts" || ext == "aac" || ext == "mid" || ext
        == "amr" || ext == "aiff" || ext == "ape" || ext == "bmp" || ext == "tif" || ext == "tiff"
        || ext == "ico" || ext == "psd" || ext == "cr2" || ext == "nef" || ext == "arw" || ext
        == "dng" || ext == "exr" || ext == "hdr" || ext == "jxl"
}

/// Whether an extension is one of fonts, databases, models, captures and
/// signatures (AT-35).
fn other_extension(ext: &str) -> (r: bool)
    ensures
        r == spec_other_extension(ext@),
{
    ext == "ttf" || ext == "otf" || ext == "woff" || ext == "woff2" || ext == "sqlite" || ext
        == "db" || ext == "parquet" || ext == "blend" || ext == "gltf" || ext == "glb" || ext
        == "pcap" || ext == "pcapng" || ext == "gpg" || ext == "sig"
}

/// Whether any type on the allow-list is known by an extension (AT-36).
fn any_type_extension(ext: &str) -> (r: bool)
    ensures
        r == exists|any: MimeKey| spec_type_extension(any, ext@),
{
    type_extension(MimeKey::Jpeg, ext) || type_extension(MimeKey::Png, ext) || type_extension(
        MimeKey::Gif,
        ext,
    ) || type_extension(MimeKey::Webp, ext) || type_extension(MimeKey::Heic, ext) || type_extension(
        MimeKey::Avif,
        ext,
    ) || type_extension(MimeKey::Mp4, ext) || type_extension(MimeKey::Webm, ext) || type_extension(
        MimeKey::QuickTime,
        ext,
    ) || type_extension(MimeKey::Ogg, ext) || type_extension(MimeKey::Mp3, ext) || type_extension(
        MimeKey::M4a,
        ext,
    ) || type_extension(MimeKey::Flac, ext) || type_extension(MimeKey::Wav, ext) || type_extension(
        MimeKey::Pdf,
        ext,
    ) || type_extension(MimeKey::Zip, ext) || type_extension(MimeKey::Text, ext)
}

/// Whether a name keeps an extension, given in small letters, under what was
/// sniffed (AT-36).
fn listed(mime: Option<MimeKey>, ext: &str) -> (r: bool)
    ensures
        r == spec_listed(mime, ext@),
{
    match mime {
        Some(mime) => type_extension(mime, ext),
        None => any_type_extension(ext) || packed_extension(ext) || recorded_extension(ext)
            || other_extension(ext),
    }
}

/// An ASCII capital as its small letter, and any other character as it is
/// (AT-33).
fn lower(c: char) -> (r: char)
    ensures
        r == spec_lower(c),
{
    if 'A' <= c && c <= 'Z' {
        ((c as u8) + 0x20) as char
    } else {
        c
    }
}

/// The extension of a name, in small letters (AT-33).
fn folded_extension(name: &str) -> (ext: String)
    ensures
        ext@ == spec_folded(spec_name_extension(name@)),
{
    let mut ext = String::new();
    // Whether a full stop that is not the first character came before.
    let mut dotted = false;
    let mut first = true;
    proof {
        assert(ext@ =~= spec_folded(Seq::<char>::empty()));
    }
    for c in it: name.chars()
        invariant
            it.seq() == name@,
            first == (it.index() == 0),
            dotted == (spec_last_dot(name@.subrange(0, it.index())) matches Some(at) && at > 0),
            ext@ == spec_folded(spec_name_extension(name@.subrange(0, it.index()))),
    {
        proof {
            let i = it.index();
            assert(c == name@[i]);
            lemma_extension_step(name@.subrange(0, i), c);
            assert(name@.subrange(0, i + 1) =~= name@.subrange(0, i).push(c));
        }
        if c == '.' {
            dotted = !first;
            ext = String::new();
        } else if dotted {
            ext.push(lower(c));
        }
        first = false;
    }
    proof {
        assert(name@.subrange(0, name@.len() as int) =~= name@);
    }
    ext
}

/// Whether a name's first character is a full stop (AT-36).
fn dotfile(name: &str) -> (r: bool)
    ensures
        r == spec_dotfile(name@),
{
    let bytes = utf8(name);
    proof {
        lemma_first_byte(name@);
    }
    !bytes.is_empty() && bytes[0] == 0x2e
}

/// What a file is saved as that was sniffed so (AT-68).
fn taken_for(sniffed: Sniffed) -> (taken: Sniffed)
    ensures
        taken == spec_taken_for(sniffed),
{
    match sniffed.mime {
        Some(MimeKey::Svg) => Sniffed { stem: sniffed.stem, mime: Some(MimeKey::Text) },
        _ => sniffed,
    }
}

/// A name that keeps its extension or gets one after it (AT-36).
fn extended(sniffed: Sniffed, name: String) -> (extended: String)
    ensures
        extended@ == spec_extended(sniffed, name@),
{
    let keeps = {
        let name = name.as_str();
        let ext = folded_extension(name);
        !dotfile(name) && listed(sniffed.mime, ext.as_str())
    };
    if keeps {
        return name;
    }
    let mut extended = name;
    extended.push('.');
    extended.push_str(
        match sniffed.mime {
            Some(MimeKey::Svg) => extension(MimeKey::Text),
            Some(mime) => extension(mime),
            None => "bin",
        },
    );
    extended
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
/// - AT-40: the name does not begin with a space (U+0020), which Windows'
///   save dialog would drop: the spaces the offered name begins with, or that
///   only bidirectional controls stand before, are left out, before the rules
///   on a first full stop and on device names look at the name.
/// - AT-41: the name holds no percent sign, with which Windows' save dialog
///   would read an environment variable's name and put its value there: each
///   `%` of the offered name is replaced by `_`.
/// - AT-28: the name is no reserved device name of Windows (`CON`, `PRN`,
///   `AUX`, `NUL`, `COM1` to `COM9`, `LPT1` to `LPT9`, with or without an
///   extension): such a name gets a `_` before it.
/// - AT-29, AT-38: the name has at most 255 bytes of UTF-8. An offered name
///   of more than 240 is cut between two characters, and an extension it
///   would have kept is kept through the cut.
/// - AT-68: for an SVG the name is the one for a text, so never one that ends
///   in `.svg`. No received file is sniffed as an SVG; this keeps the answer
///   safe if one were.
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
        // AT-40. No space at the beginning.
        name@[0] != ' ',
        // AT-41. No percent sign.
        forall|k: int| 0 <= k < name@.len() ==> #[trigger] name@[k] != '%',
        // AT-28. No reserved device name.
        !spec_reserved(name@),
        // AT-68. Whatever was sniffed, no `.svg` at the end, in any case: a
        // browser would run what it holds.
        !ends_in_svg(name@),
        // AT-29. Within the longest name the file systems allow.
        vstd::utf8::encode_utf8(name@).len() <= 255,
{
    proof {
        lemma_at19_never_a_name_the_shell_interprets(sniffed, offered@);
        lemma_at36_the_name_stays_or_gets_one_extension(sniffed, offered@);
        lemma_saved_name_is_clean(sniffed, offered@);
        lemma_saved_name_front(sniffed, offered@);
        lemma_saved_name_is_listed(sniffed, offered@);
        lemma_saved_name_is_no_svg(sniffed, offered@);
        lemma_at36_a_dotfile_never_stays(sniffed, offered@);
    }
    let cut = cut(cleaned(offered));
    let blank = {
        let cut_text = text(cut.as_slice());
        let bytes = utf8(cut_text.as_str());
        trimmed_len(bytes) == 0
    };
    if blank {
        return neutral_name(taken_for(sniffed));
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
/// that does not begin with a space (AT-40), is no device name and has at
/// most 240 bytes is the beginning of its saved name.
pub proof fn lemma_at36_the_name_stays_or_gets_one_extension(sniffed: Sniffed, offered: Seq<char>)
    ensures
        ({
            let cut = spec_cut(spec_cleaned(offered));
            let kept = spec_unreserved(cut);
            let saved = spec_saved_name(sniffed, offered);
            let blank = spec_trimmed(vstd::utf8::encode_utf8(cut)).len() == 0;
            let listed = spec_listed(sniffed.mime, spec_folded(spec_name_extension(kept)));
            &&& blank ==> saved == spec_neutral(spec_taken_for(sniffed))
            &&& !blank ==> (saved == kept <==> kept[0] != '.' && listed)
            &&& !blank && (kept[0] == '.' || !listed) ==> match sniffed.mime {
                Some(MimeKey::Svg) => saved == (kept + seq!['.']) + spec_extension(MimeKey::Text),
                Some(mime) => saved == (kept + seq!['.']) + spec_extension(mime),
                None => saved == kept + ".bin"@,
            }
        }),
        (forall|k: int| 0 <= k < offered.len() ==> spec_plain(#[trigger] offered[k])) && offered[0]
            != ' ' && !spec_reserved(offered) && vstd::utf8::encode_utf8(offered).len() <= 240
            && spec_trimmed(vstd::utf8::encode_utf8(offered)).len() > 0 ==> offered.is_prefix_of(
            spec_saved_name(sniffed, offered),
        ),
{
    let cut = spec_cut(spec_cleaned(offered));
    let kept = spec_unreserved(cut);
    let own = spec_own_extension(sniffed.mime);
    if spec_trimmed(vstd::utf8::encode_utf8(cut)).len() > 0 {
        lemma_not_blank(cut);
        assert(((kept + seq!['.']) + own).len() > kept.len());
        reveal_strlit(".bin");
        reveal_strlit("bin");
        assert((kept + seq!['.']) + "bin"@ =~= kept + ".bin"@);
    }
    if (forall|k: int| 0 <= k < offered.len() ==> spec_plain(#[trigger] offered[k])) && offered[0]
        != ' ' && !spec_reserved(offered) && vstd::utf8::encode_utf8(offered).len() <= 240
        && spec_trimmed(vstd::utf8::encode_utf8(offered)).len() > 0 {
        lemma_cleaned(offered);
        lemma_extended(sniffed, offered);
    }
}

/// AT-68. An SVG is saved just as a text is, whatever name was offered: where
/// D300's own example has `drawing.svg.txt`, a file sniffed as an SVG has it
/// too. Then in values: a name that stays, one that begins with a full stop,
/// and a blank one.
pub proof fn lemma_at68_an_svg_is_saved_as_a_text(stem: super::Stem, offered: Seq<char>)
    ensures
        ({
            let svg = Sniffed { stem, mime: Some(MimeKey::Svg) };
            let file = Sniffed { stem: super::Stem::File, mime: Some(MimeKey::Svg) };
            &&& spec_saved_name(svg, offered) == spec_saved_name(
                Sniffed { stem, mime: Some(MimeKey::Text) },
                offered,
            )
            &&& spec_saved_name(svg, "drawing.svg"@) == "drawing.svg.txt"@
            &&& spec_saved_name(svg, "notes.md"@) == "notes.md"@
            &&& spec_saved_name(svg, ".bashrc"@) == ".bashrc.txt"@
            &&& spec_saved_name(file, ""@) == "file.txt"@
        }),
{
    lemma_value_drawing_svg_as_text(stem);
    lemma_value_notes_md_as_text(stem);
    lemma_value_dot_bashrc_as_text(stem);
    reveal_strlit("");
    reveal_strlit("file");
    reveal_strlit("txt");
    reveal_strlit("file.txt");
    assert(spec_cleaned(""@) =~= Seq::<char>::empty());
    assert(vstd::utf8::encode_utf8(Seq::<char>::empty()) =~= Seq::<u8>::empty());
    assert(spec_neutral(Sniffed { stem: super::Stem::File, mime: Some(MimeKey::Text) })
        =~= "file.txt"@);
}

/// No saved name ends in `.svg`, in any case, whatever was sniffed (AT-68).
proof fn lemma_saved_name_is_no_svg(sniffed: Sniffed, offered: Seq<char>)
    ensures
        !ends_in_svg(spec_saved_name(sniffed, offered)),
{
    let name = spec_saved_name(sniffed, offered);
    lemma_saved_name_is_listed(sniffed, offered);
    if ends_in_svg(name) {
        let stem = name.subrange(0, name.len() - 4);
        let ext = name.subrange(name.len() - 3, name.len() as int);
        assert(name =~= (stem + seq!['.']) + ext);
        lemma_ext(stem, ext);
        reveal_strlit("svg");
        lemma_at35_left_out_on_purpose(sniffed.mime);
        if stem.len() > 0 {
            assert(spec_folded(ext) =~= "svg"@);
        } else {
            lemma_listed_chars(sniffed.mime, spec_folded(Seq::<char>::empty()));
        }
    }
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
    let saved = spec_saved_name(sniffed, offered);
    lemma_saved_name_is_clean(sniffed, offered);
    lemma_saved_name_front(sniffed, offered);
    lemma_saved_name_is_listed(sniffed, offered);
    lemma_cleaned(saved);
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
    if offered.len() > 0 && offered[0] == '.' {
        let cleaned = spec_cleaned(offered);
        let cut = spec_cut(cleaned);
        let saved = spec_saved_name(sniffed, offered);
        lemma_cleaned_front(offered);
        lemma_cut_front(cleaned);
        lemma_unreserved_front(cut);
        lemma_neutral_front(sniffed);
        if saved == offered {
            // Then the offered name is clean, so the cut name is the offered
            // one, and the saved name is longer.
            lemma_saved_name_is_clean(sniffed, offered);
            lemma_cleaned(offered);
        }
    }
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
        spec_neutral(spec_taken_for(sniffed))[0] != '.',
        ({
            let cleaned = spec_cleaned(name);
            spec_saved_name(sniffed, name)[0] == '.' <==> {
                &&& cleaned.len() > 0
                &&& cleaned[0] == '.'
                &&& spec_trimmed(vstd::utf8::encode_utf8(spec_cut(cleaned))).len() > 0
            }
        }),
{
    let cleaned = spec_cleaned(name);
    let cut = spec_cut(cleaned);
    lemma_neutral_front(sniffed);
    if name.len() > 0 {
        lemma_cut_front(name);
        lemma_unreserved_front(name);
    }
    if spec_trimmed(vstd::utf8::encode_utf8(cut)).len() > 0 {
        lemma_not_blank(cut);
        if cleaned.len() == 0 {
            lemma_at29_the_cut(cleaned, cleaned);
        }
        lemma_cut_front(cleaned);
        lemma_unreserved_front(cut);
        lemma_extended(sniffed, spec_unreserved(cut));
    }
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
    lemma_value_photo_jpeg_as_jpeg(stem);
    lemma_value_report_docx_as_zip(stem);
    lemma_value_notes_md_as_text(stem);
    lemma_value_setup_exe_as_unknown(stem);
    lemma_value_photo_jpg_scr_as_unknown(stem);
    lemma_value_dot_bashrc_as_unknown(stem);
    lemma_value_photo_jpg_as_jpeg(stem);
    lemma_value_film_mkv_as_unknown(stem);
    lemma_value_photo_png_as_jpeg(stem);
    lemma_value_page_html_as_text(stem);
    lemma_value_drawing_svg_as_text(stem);
    lemma_value_app_apk_as_zip(stem);
    lemma_value_notes_md_as_unknown(stem);
    lemma_value_a_tar_gz_as_unknown(stem);
    lemma_value_dot_tmux_conf_as_text(stem);
    lemma_value_dot_alacritty_toml_as_text(stem);
    lemma_value_dot_yarnrc_yml_as_text(stem);
    lemma_value_dot_bashrc_as_text(stem);
    lemma_value_dot_notes_txt_as_text(stem);
    lemma_value_tmux_conf_as_text(stem);
    lemma_value_dot_tmux_conf_as_unknown(stem);
    lemma_value_voice_weba_as_webm(stem);
    lemma_value_clip_3gp_as_unknown(stem);
    lemma_value_song_m4a_as_mp4(stem);
    lemma_value_track_gpx_as_text(stem);
    lemma_value_photo_as_jpeg(stem);
    lemma_value_dot_jpg_as_jpeg(stem);
    lemma_value_photo_as_unknown(stem);
    lemma_value_x_pdf_dot_as_unknown(stem);
    lemma_value_x_pdf_space_as_unknown(stem);
    lemma_value_x_lnk_as_unknown(stem);
    lemma_value_separator(stem);
    lemma_value_question(stem);
    lemma_value_device(stem);
    lemma_value_blank(stem);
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
    if forall|k: int| 0 <= k < ext.len() ==> #[trigger] ext[k] != '.' {
        lemma_last_dot(ext);
        lemma_ext(stem, ext);
    }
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
    lemma_ext(seq!['a'], seq!['p', 'n', 'g']);
    assert((seq!['a'] + seq!['.']) + seq!['p', 'n', 'g'] =~= seq!['a', '.', 'p', 'n', 'g']);
    lemma_ext(seq!['a', '.', 't', 'a', 'r'], seq!['g', 'z']);
    assert((seq!['a', '.', 't', 'a', 'r'] + seq!['.']) + seq!['g', 'z'] =~= seq![
        'a',
        '.',
        't',
        'a',
        'r',
        '.',
        'g',
        'z',
    ]);
    lemma_ext(seq!['.', 'a'], seq!['g', 'z']);
    assert((seq!['.', 'a'] + seq!['.']) + seq!['g', 'z'] =~= seq!['.', 'a', '.', 'g', 'z']);
    lemma_ext(seq!['a'], seq!['g', 'z', ' ']);
    assert((seq!['a'] + seq!['.']) + seq!['g', 'z', ' '] =~= seq!['a', '.', 'g', 'z', ' ']);
    lemma_ext(Seq::<char>::empty(), seq!['g', 'z']);
    assert((Seq::<char>::empty() + seq!['.']) + seq!['g', 'z'] =~= seq!['.', 'g', 'z']);
    lemma_ext(seq!['a', '.', 'g', 'z'], Seq::<char>::empty());
    assert((seq!['a', '.', 'g', 'z'] + seq!['.']) + Seq::<char>::empty() =~= seq![
        'a',
        '.',
        'g',
        'z',
        '.',
    ]);
    lemma_last_dot(seq!['g', 'z']);
    assert(spec_folded(seq!['J', 'p', 'G', '7', 'Z']) =~= seq!['j', 'p', 'g', '7', 'z']);
    assert(spec_folded(seq!['m', '\u{212a}', 'v']) =~= seq!['m', '\u{212a}', 'v']);
    assert(spec_folded(seq!['@', '[', '\u{c4}']) =~= seq!['@', '[', '\u{c4}']);
}

/// AT-34, AT-35. What the lists are made of. Each type but the SVG, which is
/// saved as a text (AT-68), is known by its own extension, and `bin` is on the
/// list of the further data; every extension listed has one to eight
/// characters, each a small ASCII letter or a digit; and each stands on one
/// list alone.
pub proof fn lemma_at34_the_lists_are_well_formed(a: MimeKey, b: MimeKey, ext: Seq<char>)
    ensures
        !(a is Svg) ==> spec_type_extension(a, spec_extension(a)),
        spec_data_extension("bin"@),
        spec_listed(None, ext) ==> {
            &&& 1 <= ext.len() <= 8
            &&& forall|k: int|
                0 <= k < ext.len() ==> {
                    let c = #[trigger] ext[k];
                    ('a' <= c && c <= 'z') || ('0' <= c && c <= '9')
                }
        },
        !(a is Svg) && !(b is Svg) && spec_type_extension(a, ext) && spec_type_extension(b, ext)
            ==> a == b,
        spec_data_extension(ext) ==> !spec_type_extension(a, ext),
{
    lemma_listed_chars(None, ext);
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
    reveal_strlit("jpeg");
    assert(seq!['j', 'p', 'e', 'g'] =~= "jpeg"@);
    reveal_strlit("jpe");
    assert(seq!['j', 'p', 'e'] =~= "jpe"@);
    reveal_strlit("jfif");
    assert(seq!['j', 'f', 'i', 'f'] =~= "jfif"@);
    reveal_strlit("apng");
    assert(seq!['a', 'p', 'n', 'g'] =~= "apng"@);
    reveal_strlit("heif");
    assert(seq!['h', 'e', 'i', 'f'] =~= "heif"@);
    reveal_strlit("hif");
    assert(seq!['h', 'i', 'f'] =~= "hif"@);
    reveal_strlit("m4v");
    assert(seq!['m', '4', 'v'] =~= "m4v"@);
    reveal_strlit("weba");
    assert(seq!['w', 'e', 'b', 'a'] =~= "weba"@);
    reveal_strlit("qt");
    assert(seq!['q', 't'] =~= "qt"@);
    reveal_strlit("oga");
    assert(seq!['o', 'g', 'a'] =~= "oga"@);
    reveal_strlit("ogv");
    assert(seq!['o', 'g', 'v'] =~= "ogv"@);
    reveal_strlit("opus");
    assert(seq!['o', 'p', 'u', 's'] =~= "opus"@);
    reveal_strlit("m4b");
    assert(seq!['m', '4', 'b'] =~= "m4b"@);
    reveal_strlit("wave");
    assert(seq!['w', 'a', 'v', 'e'] =~= "wave"@);
    reveal_strlit("ai");
    assert(seq!['a', 'i'] =~= "ai"@);
    reveal_strlit("docx");
    assert(seq!['d', 'o', 'c', 'x'] =~= "docx"@);
    reveal_strlit("xlsx");
    assert(seq!['x', 'l', 's', 'x'] =~= "xlsx"@);
    reveal_strlit("pptx");
    assert(seq!['p', 'p', 't', 'x'] =~= "pptx"@);
    reveal_strlit("odt");
    assert(seq!['o', 'd', 't'] =~= "odt"@);
    reveal_strlit("ods");
    assert(seq!['o', 'd', 's'] =~= "ods"@);
    reveal_strlit("odp");
    assert(seq!['o', 'd', 'p'] =~= "odp"@);
    reveal_strlit("odg");
    assert(seq!['o', 'd', 'g'] =~= "odg"@);
    reveal_strlit("epub");
    assert(seq!['e', 'p', 'u', 'b'] =~= "epub"@);
    reveal_strlit("cbz");
    assert(seq!['c', 'b', 'z'] =~= "cbz"@);
    reveal_strlit("3mf");
    assert(seq!['3', 'm', 'f'] =~= "3mf"@);
    reveal_strlit("md");
    assert(seq!['m', 'd'] =~= "md"@);
    reveal_strlit("csv");
    assert(seq!['c', 's', 'v'] =~= "csv"@);
    reveal_strlit("json");
    assert(seq!['j', 's', 'o', 'n'] =~= "json"@);
    reveal_strlit("yaml");
    assert(seq!['y', 'a', 'm', 'l'] =~= "yaml"@);
    reveal_strlit("srt");
    assert(seq!['s', 'r', 't'] =~= "srt"@);
    reveal_strlit("ics");
    assert(seq!['i', 'c', 's'] =~= "ics"@);
    reveal_strlit("rs");
    assert(seq!['r', 's'] =~= "rs"@);
    reveal_strlit("h");
    assert(seq!['h'] =~= "h"@);
    reveal_strlit("cpp");
    assert(seq!['c', 'p', 'p'] =~= "cpp"@);
    reveal_strlit("doc");
    assert(seq!['d', 'o', 'c'] =~= "doc"@);
    reveal_strlit("7z");
    assert(seq!['7', 'z'] =~= "7z"@);
    reveal_strlit("rar");
    assert(seq!['r', 'a', 'r'] =~= "rar"@);
    reveal_strlit("gz");
    assert(seq!['g', 'z'] =~= "gz"@);
    reveal_strlit("tar");
    assert(seq!['t', 'a', 'r'] =~= "tar"@);
    reveal_strlit("mkv");
    assert(seq!['m', 'k', 'v'] =~= "mkv"@);
    reveal_strlit("avi");
    assert(seq!['a', 'v', 'i'] =~= "avi"@);
    reveal_strlit("3gp");
    assert(seq!['3', 'g', 'p'] =~= "3gp"@);
    reveal_strlit("3g2");
    assert(seq!['3', 'g', '2'] =~= "3g2"@);
    reveal_strlit("bmp");
    assert(seq!['b', 'm', 'p'] =~= "bmp"@);
    reveal_strlit("tiff");
    assert(seq!['t', 'i', 'f', 'f'] =~= "tiff"@);
    reveal_strlit("ttf");
    assert(seq!['t', 't', 'f'] =~= "ttf"@);
    reveal_strlit("sqlite");
    assert(seq!['s', 'q', 'l', 'i', 't', 'e'] =~= "sqlite"@);
    reveal_strlit("gpg");
    assert(seq!['g', 'p', 'g'] =~= "gpg"@);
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
    hide(spec_listed);
    lemma_left_out_1(mime);
    lemma_left_out_2(mime);
    lemma_left_out_3(mime);
    lemma_left_out_4(mime);
    lemma_left_out_5(mime);
    lemma_left_out_6(mime);
    lemma_ts_is_no_text();
}

/// AT-35, part 1 of 6: `html` to `cmd`.
proof fn lemma_left_out_1(mime: Option<MimeKey>)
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
{
}

/// AT-35, part 2 of 6: `ps1` to `xlsm`.
proof fn lemma_left_out_2(mime: Option<MimeKey>)
    ensures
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
{
}

/// AT-35, part 3 of 6: `exe` to `theme`.
proof fn lemma_left_out_3(mime: Option<MimeKey>)
    ensures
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
{
}

/// AT-35, part 4 of 6: `library-ms` to `wsf`.
proof fn lemma_left_out_4(mime: Option<MimeKey>)
    ensures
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
{
}

/// AT-35, part 5 of 6: `cpl` to `vhd`.
proof fn lemma_left_out_5(mime: Option<MimeKey>)
    ensures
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
{
}

/// AT-35, part 6 of 6: `vhdx` to `pls`.
proof fn lemma_left_out_6(mime: Option<MimeKey>)
    ensures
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
{
}

/// AT-35: `ts` is no extension of text.
proof fn lemma_ts_is_no_text()
    ensures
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
    let ext = spec_name_extension(name);
    if spec_listed(mime, spec_folded(ext)) {
        lemma_listed_ext(mime, ext);
        lemma_last_dot(name);
        let at = spec_last_dot(name)->0;
        assert(name =~= (name.subrange(0, at) + seq!['.']) + ext);
        lemma_listed_ending(mime, name.subrange(0, at), ext);
    }
}

/// AT-38. A cut never turns an extension into another. A name whose
/// extension has at most 15 bytes, as every listed one has, has the same
/// extension after the cut. So where the cleaned name's extension is listed
/// for what was sniffed, the saved name has that extension, as it was
/// written, and nothing after it; where the name begins with a full stop, it
/// is the cut name and the type's own extension after it (AT-36).
#[verifier::spinoff_prover]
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
    hide(spec_listed);
    hide(spec_shell_interpreted);
    hide(spec_reserved);
    let ext = spec_name_extension(offered);
    if 0 < ext.len() && vstd::utf8::encode_utf8(ext).len() <= 15 {
        lemma_cut_extension(offered);
    }
    let cleaned = spec_cleaned(offered);
    let cut = spec_cut(cleaned);
    let ext = spec_name_extension(cleaned);
    if spec_listed(sniffed.mime, spec_folded(ext)) {
        lemma_listed_ext(sniffed.mime, ext);
        lemma_cut_extension(cleaned);
        lemma_at37_no_listed_extension_is_interpreted(sniffed.mime, cut);
        lemma_encode_split(cut, cut.len() as int);
        lemma_cut_front(cleaned);
        lemma_unreserved_front(cut);
        assert(cut.subrange(0, cut.len() as int) =~= cut);
        lemma_unreserved_extension(cut);
    }
}

/// A `_` before a name leaves its extension as it is.
proof fn lemma_unreserved_extension(name: Seq<char>)
    requires
        0 < spec_name_extension(name).len(),
    ensures
        spec_name_extension(spec_unreserved(name)) == spec_name_extension(name),
{
    hide(spec_reserved);
    let ext = spec_name_extension(name);
    lemma_last_dot(name);
    let at = spec_last_dot(name)->0;
    assert(name =~= (name.subrange(0, at) + seq!['.']) + ext);
    assert forall|k: int| 0 <= k < ext.len() implies #[trigger] ext[k] != '.' by {
        assert(ext[k] == name[at + 1 + k]);
    }
    lemma_ext(seq!['_'] + name.subrange(0, at), ext);
    assert(seq!['_'] + name =~= ((seq!['_'] + name.subrange(0, at)) + seq!['.']) + ext);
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

/// AT-27, AT-39 to AT-41. Cleaning, said without `spec_cleaned`'s recursion.
/// Which characters stay is a list of code points. A cleaned name holds only
/// characters that stay, is never longer than the name, and is the name
/// when that held only such characters and does not begin with a space
/// (AT-40). A bidirectional control changes nothing, wherever it stands: a
/// name with one more, at its beginning, inside it or at its end, is cleaned
/// to the same name. Cleaning goes character by character: a cleaned name is
/// the beginning of what any longer name gives. Two names cleaned and joined
/// are the joined names cleaned, unless the first one's cleaned form holds
/// something and the second begins with a space, or has only bidirectional
/// controls before its first one: that space goes when the second name is
/// cleaned alone and stays behind the first (AT-40), so the joined names then
/// give more. And one character alone is left out, replaced by `_` or kept.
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
            &&& c != '%'
            &&& c as u32 >= 0x20
            &&& !(0x7f <= c as u32 <= 0x9f)
            &&& !(0x202a <= c as u32 <= 0x202e)
            &&& !(0x2066 <= c as u32 <= 0x2069)
        },
        forall|k: int| 0 <= k < spec_cleaned(a).len() ==> spec_plain(#[trigger] spec_cleaned(a)[k]),
        spec_cleaned(a).len() <= a.len(),
        (forall|k: int| 0 <= k < a.len() ==> spec_plain(#[trigger] a[k])) && (a.len() > 0 ==> a[0]
            != ' ') ==> spec_cleaned(a) == a,
        (0x202a <= c as u32 <= 0x202e) || (0x2066 <= c as u32 <= 0x2069) ==> spec_cleaned(
            (a + seq![c]) + b,
        ) == spec_cleaned(a + b),
        spec_cleaned(a).is_prefix_of(spec_cleaned(a + b)),
        ({
            let space_first = exists|n: int|
                0 <= n < b.len() && #[trigger] b[n] == ' ' && forall|k: int|
                    0 <= k < n ==> {
                        let one = #[trigger] b[k];
                        (0x202a <= one as u32 <= 0x202e) || (0x2066 <= one as u32 <= 0x2069)
                    };
            &&& spec_cleaned(a).len() == 0 || !space_first ==> spec_cleaned(a + b) == spec_cleaned(
                a,
            ) + spec_cleaned(b)
            &&& spec_cleaned(a).len() > 0 && space_first ==> spec_cleaned(a + b).len()
                > spec_cleaned(a).len() + spec_cleaned(b).len()
        }),
        (0x202a <= c as u32 <= 0x202e) || (0x2066 <= c as u32 <= 0x2069) ==> spec_cleaned(seq![c])
            == Seq::<char>::empty(),
        c == '/' || c == '\\' || c == ':' || (c as u32) < 0x20 || (0x7f <= c as u32 <= 0x9f)
            ==> spec_cleaned(seq![c]) == seq!['_'],
        c == '<' || c == '>' || c == '"' || c == '|' || c == '?' || c == '*' || c == '%'
            ==> spec_cleaned(seq![c]) == seq!['_'],
        spec_plain(c) && c != ' ' ==> spec_cleaned(seq![c]) == seq![c],
{
    lemma_cleaned(a);
    if spec_bidi(c) {
        lemma_cleaned_without(a, c, b);
    }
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
/// left-to-right mark, which reorders nothing by itself, stays. So does a
/// space between two characters, or behind one.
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
        spec_cleaned(seq!['a', ' ', ' ', 'b', ' ']) == seq!['a', ' ', ' ', 'b', ' '],
{
    reveal_with_fuel(spec_cleaned, 8);
}

/// AT-40, of the cleaning. A cleaned name does not begin with a space. The
/// spaces and the bidirectional controls before a name change nothing in what
/// it is cleaned to, in any order and however many, and a name of nothing
/// else is cleaned to the empty name. No other space goes: behind a character
/// that gives one in the cleaned name a space stays, and a name of characters
/// that stay loses exactly the `n` spaces it begins with.
pub proof fn lemma_at40_no_space_at_the_beginning(name: Seq<char>, c: char, n: int)
    ensures
        spec_cleaned(name).len() > 0 ==> spec_cleaned(name)[0] != ' ',
        c == ' ' || (0x202a <= c as u32 <= 0x202e) || (0x2066 <= c as u32 <= 0x2069)
            ==> spec_cleaned(seq![c] + name) == spec_cleaned(name),
        spec_cleaned(name).len() == 0 <==> forall|k: int|
            0 <= k < name.len() ==> {
                let one = #[trigger] name[k];
                one == ' ' || (0x202a <= one as u32 <= 0x202e) || (0x2066 <= one as u32 <= 0x2069)
            },
        spec_cleaned(name).len() > 0 ==> spec_cleaned(name.push(' ')) == spec_cleaned(name).push(
            ' ',
        ),
        0 <= n <= name.len() && (forall|k: int| 0 <= k < n ==> #[trigger] name[k] == ' ') && (n
            < name.len() ==> name[n] != ' ') && (forall|k: int|
            0 <= k < name.len() ==> spec_plain(#[trigger] name[k])) ==> spec_cleaned(name)
            == name.subrange(n, name.len() as int),
{
    lemma_cleaned_blank(name);
    if c == ' ' || spec_bidi(c) {
        lemma_cleaned_blank(seq![c]);
        lemma_cleaned_concat(seq![c], name);
    }
    assert(name.push(' ').drop_last() =~= name);
    if 0 <= n <= name.len() && (forall|k: int| 0 <= k < n ==> #[trigger] name[k] == ' ') && (n
        < name.len() ==> name[n] != ' ') && (forall|k: int|
        0 <= k < name.len() ==> spec_plain(#[trigger] name[k])) {
        let spaces = name.subrange(0, n);
        let rest = name.subrange(n, name.len() as int);
        assert(spaces + rest =~= name);
        lemma_cleaned_blank(spaces);
        lemma_cleaned_concat(spaces, rest);
        lemma_cleaned(rest);
    }
}

/// AT-40, of the whole rule. A space before an offered name, or a
/// bidirectional control, changes nothing in the name that is saved. So a name
/// behind spaces is judged as the save dialog will leave it: a dotfile behind
/// one is a dotfile (AT-36) and a device name a device name (AT-28), and
/// spaces do not count towards the cut (AT-29).
pub proof fn lemma_at40_a_space_before_a_name_changes_nothing(
    sniffed: Sniffed,
    offered: Seq<char>,
    c: char,
)
    ensures
        spec_saved_name(sniffed, offered)[0] != ' ',
        c == ' ' || (0x202a <= c as u32 <= 0x202e) || (0x2066 <= c as u32 <= 0x2069)
            ==> spec_saved_name(sniffed, seq![c] + offered) == spec_saved_name(sniffed, offered),
{
    lemma_saved_name_front(sniffed, offered);
    lemma_at40_no_space_at_the_beginning(offered, c, 0);
}

/// AT-40 in values. The three names the save dialog of Windows was tried
/// with on 2026-12-22 first, each as it is saved now; then a name that loses
/// its space alone, a space behind a bidirectional control and before one, a
/// space behind a replaced character, which stays, as every other does, a
/// name of spaces alone, and the characters like a space that the dialog
/// keeps.
pub proof fn lemma_at40_in_values(stem: super::Stem)
    ensures
        ({
            let known = |mime: MimeKey| Sniffed { stem, mime: Some(mime) };
            let unknown = Sniffed { stem, mime: None };
            &&& spec_saved_name(known(MimeKey::Text), " .yarnrc.yml"@) == ".yarnrc.yml.txt"@
            &&& spec_saved_name(known(MimeKey::Text), " NUL.txt"@) == "_NUL.txt"@
            &&& spec_saved_name(known(MimeKey::Text), "   .e.txt"@) == ".e.txt.txt"@
            &&& spec_saved_name(known(MimeKey::Jpeg), " photo.jpg"@) == "photo.jpg"@
            &&& spec_saved_name(known(MimeKey::Jpeg), "my photo.jpg"@) == "my photo.jpg"@
            &&& spec_saved_name(unknown, "   "@) == "file.bin"@
        }),
        spec_cleaned(seq!['\u{202e}', ' ', '.', 'a']) == seq!['.', 'a'],
        spec_cleaned(seq![' ', '\u{2066}', ' ', '.', 'a']) == seq!['.', 'a'],
        spec_cleaned(seq!['/', ' ', '.', 'a']) == seq!['_', ' ', '.', 'a'],
        spec_cleaned(seq!['.', ' ', 'a']) == seq!['.', ' ', 'a'],
        spec_cleaned(seq!['\t', ' ', 'a']) == seq!['_', ' ', 'a'],
        spec_cleaned(seq!['\u{a0}', '.', 'a']) == seq!['\u{a0}', '.', 'a'],
        spec_cleaned(seq!['\u{3000}', '.', 'a']) == seq!['\u{3000}', '.', 'a'],
        spec_cleaned(seq!['\u{200b}', ' ', '.', 'a']) == seq!['\u{200b}', ' ', '.', 'a'],
{
    hide(spec_saved_name);
    reveal_strlit(" .yarnrc.yml");
    reveal_strlit(".yarnrc.yml");
    reveal_strlit(" NUL.txt");
    reveal_strlit("NUL.txt");
    reveal_strlit(" photo.jpg");
    reveal_strlit("photo.jpg");
    lemma_value_dot_yarnrc_yml_as_text(stem);
    lemma_value_behind_a_space(
        Sniffed { stem, mime: Some(MimeKey::Text) },
        " .yarnrc.yml"@,
        ".yarnrc.yml"@,
    );
    lemma_value_device(stem);
    lemma_value_behind_a_space(
        Sniffed { stem, mime: Some(MimeKey::Text) },
        " NUL.txt"@,
        "NUL.txt"@,
    );
    lemma_value_three_spaces(stem);
    lemma_value_photo_small_jpg_as_jpeg(stem);
    lemma_value_behind_a_space(
        Sniffed { stem, mime: Some(MimeKey::Jpeg) },
        " photo.jpg"@,
        "photo.jpg"@,
    );
    lemma_value_my_photo_as_jpeg(stem);
    lemma_value_spaces(stem);
    lemma_at40_cleaned_in_values();
}

/// AT-41, of the cleaning and of the whole rule. A cleaned name holds no
/// percent sign. A name is cleaned, and saved, as the name with `_` in the
/// place of each of its percent signs is, so that one at a name's beginning or
/// in its extension is judged as the `_` it becomes, and nothing beside a
/// percent sign changes.
pub proof fn lemma_at41_a_percent_sign_is_an_underscore(sniffed: Sniffed, offered: Seq<char>)
    ensures
        forall|k: int|
            0 <= k < spec_cleaned(offered).len() ==> #[trigger] spec_cleaned(offered)[k] != '%',
        ({
            let without = Seq::new(
                offered.len(),
                |k: int|
                    if offered[k] == '%' {
                        '_'
                    } else {
                        offered[k]
                    },
            );
            &&& spec_cleaned(offered) == spec_cleaned(without)
            &&& spec_saved_name(sniffed, offered) == spec_saved_name(sniffed, without)
        }),
{
    lemma_cleaned(offered);
    lemma_cleaned_percent(offered);
}

/// AT-41 in values. The seven names with a percent sign the save dialog of
/// Windows was tried with on 2026-12-22: three it changed, one it refused and
/// three it gave back; the four others of that test, which stay; and a percent
/// sign before a full stop, in an extension, in a device's name and before a
/// space, each judged as `_` is. Only U+0025 is replaced: the Arabic, the small and
/// the full-width percent sign stay.
pub proof fn lemma_at41_in_values(stem: super::Stem)
    ensures
        ({
            let text = Sniffed { stem, mime: Some(MimeKey::Text) };
            let jpeg = Sniffed { stem, mime: Some(MimeKey::Jpeg) };
            &&& spec_saved_name(text, "%APPDATA%.txt"@) == "_APPDATA_.txt"@
            &&& spec_saved_name(text, "%OS%.txt"@) == "_OS_.txt"@
            &&& spec_saved_name(text, "a%OS%b.txt"@) == "a_OS_b.txt"@
            &&& spec_saved_name(text, "%HOMEDRIVE%.yarnrc.yml"@) == "_HOMEDRIVE_.yarnrc.yml"@
            &&& spec_saved_name(text, "100%.txt"@) == "100_.txt"@
            &&& spec_saved_name(text, "%NOSUCH%.txt"@) == "_NOSUCH_.txt"@
            &&& spec_saved_name(text, "%5cx.txt"@) == "_5cx.txt"@
            &&& spec_saved_name(text, "~.txt"@) == "~.txt"@
            &&& spec_saved_name(text, "$env.txt"@) == "$env.txt"@
            &&& spec_saved_name(text, "a;b,c.txt"@) == "a;b,c.txt"@
            &&& spec_saved_name(text, "a...b.txt"@) == "a...b.txt"@
            &&& spec_saved_name(text, "%.tmux.conf"@) == "_.tmux.conf"@
            &&& spec_saved_name(jpeg, "photo.%jpg"@) == "photo._jpg.jpg"@
            &&& spec_saved_name(text, "NUL%.txt"@) == "NUL_.txt"@
        }),
        spec_cleaned(seq!['%', ' ', '.', 'a']) == seq!['_', ' ', '.', 'a'],
        spec_cleaned(seq![' ', '%', '%', 'a']) == seq!['_', '_', 'a'],
        spec_cleaned(seq!['\u{66a}', '\u{fe6a}', '\u{ff05}']) == seq![
            '\u{66a}',
            '\u{fe6a}',
            '\u{ff05}',
        ],
{
    hide(spec_saved_name);
    lemma_value_appdata(stem);
    lemma_value_os(stem);
    lemma_value_a_os_b(stem);
    lemma_value_homedrive(stem);
    lemma_value_hundred(stem);
    lemma_value_nosuch(stem);
    lemma_value_escape(stem);
    lemma_value_tilde(stem);
    lemma_value_dollar(stem);
    lemma_value_semicolon(stem);
    lemma_value_full_stops(stem);
    lemma_value_percent_dotfile(stem);
    lemma_value_percent_extension(stem);
    lemma_value_percent_device(stem);
    lemma_at41_cleaned_in_values();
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
/// cleaned form when it does not begin with a space.
proof fn lemma_cleaned(name: Seq<char>)
    ensures
        forall|k: int|
            0 <= k < spec_cleaned(name).len() ==> spec_plain(#[trigger] spec_cleaned(name)[k]),
        spec_cleaned(name).len() <= name.len(),
        (forall|k: int| 0 <= k < name.len() ==> spec_plain(#[trigger] name[k])) && (name.len() > 0
            ==> name[0] != ' ') ==> spec_cleaned(name) == name,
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

/// Whether a name's first character that is no bidirectional control is a
/// space.
spec fn space_first(name: Seq<char>) -> bool {
    exists|n: int|
        0 <= n < name.len() && #[trigger] name[n] == ' ' && forall|k: int|
            0 <= k < n ==> spec_bidi(#[trigger] name[k])
}

/// One character more changes `space_first` only when it is a space behind
/// bidirectional controls alone.
proof fn lemma_space_first_step(name: Seq<char>)
    requires
        name.len() > 0,
    ensures
        space_first(name) <==> space_first(name.drop_last()) || (name.last() == ' ' && forall|
            k: int,
        |
            0 <= k < name.len() - 1 ==> spec_bidi(#[trigger] name[k])),
{
    let shorter = name.drop_last();
    if space_first(shorter) {
        let n = choose|n: int|
            0 <= n < shorter.len() && #[trigger] shorter[n] == ' ' && forall|k: int|
                0 <= k < n ==> spec_bidi(#[trigger] shorter[k]);
        assert(name[n] == ' ');
        assert(forall|k: int| 0 <= k < n ==> #[trigger] name[k] == shorter[k]);
    }
    assert(name[name.len() - 1] == name.last());
    if space_first(name) {
        let n = choose|n: int|
            0 <= n < name.len() && #[trigger] name[n] == ' ' && forall|k: int|
                0 <= k < n ==> spec_bidi(#[trigger] name[k]);
        if n < shorter.len() {
            assert(shorter[n] == ' ');
        }
    }
}

/// What a name is cleaned to does not begin with a space (AT-40), and is
/// empty exactly when the name holds only spaces and bidirectional controls:
/// only the latter, unless a space stands first among the others.
proof fn lemma_cleaned_blank(name: Seq<char>)
    ensures
        spec_cleaned(name).len() > 0 ==> spec_cleaned(name)[0] != ' ',
        spec_cleaned(name).len() == 0 <==> forall|k: int|
            0 <= k < name.len() ==> #[trigger] name[k] == ' ' || spec_bidi(name[k]),
        spec_cleaned(name).len() == 0 && !space_first(name) ==> forall|k: int|
            0 <= k < name.len() ==> spec_bidi(#[trigger] name[k]),
    decreases name.len(),
{
    if name.len() > 0 {
        let shorter = name.drop_last();
        lemma_cleaned_blank(shorter);
        lemma_space_first_step(name);
        assert(forall|k: int| 0 <= k < shorter.len() ==> #[trigger] name[k] == shorter[k]);
        assert(name[name.len() - 1] == name.last());
    }
}

/// A bidirectional control changes nothing in what a name is cleaned to,
/// wherever it stands (AT-27).
proof fn lemma_cleaned_without(a: Seq<char>, c: char, b: Seq<char>)
    requires
        spec_bidi(c),
    ensures
        spec_cleaned((a + seq![c]) + b) == spec_cleaned(a + b),
    decreases b.len(),
{
    if b.len() == 0 {
        assert(((a + seq![c]) + b).drop_last() =~= a);
        assert(a + b =~= a);
    } else {
        lemma_cleaned_without(a, c, b.drop_last());
        assert(((a + seq![c]) + b).drop_last() =~= (a + seq![c]) + b.drop_last());
        assert((a + b).drop_last() =~= a + b.drop_last());
    }
}

/// A name is cleaned as the name with `_` for each percent sign is (AT-41).
proof fn lemma_cleaned_percent(name: Seq<char>)
    ensures
        spec_cleaned(name) == spec_cleaned(
            Seq::new(
                name.len(),
                |k: int|
                    if name[k] == '%' {
                        '_'
                    } else {
                        name[k]
                    },
            ),
        ),
    decreases name.len(),
{
    let without = |name: Seq<char>|
        Seq::new(
            name.len(),
            |k: int|
                if name[k] == '%' {
                    '_'
                } else {
                    name[k]
                },
        );
    if name.len() > 0 {
        lemma_cleaned_percent(name.drop_last());
        assert(without(name).drop_last() =~= without(name.drop_last()));
    }
}

/// `lemma_cleaned_concat`, said with `space_first`.
proof fn lemma_cleaned_joined(a: Seq<char>, b: Seq<char>)
    ensures
        spec_cleaned(a).is_prefix_of(spec_cleaned(a + b)),
        spec_cleaned(a).len() == 0 || !space_first(b) ==> spec_cleaned(a + b) == spec_cleaned(a)
            + spec_cleaned(b),
        spec_cleaned(a).len() > 0 && space_first(b) ==> spec_cleaned(a + b).len() > spec_cleaned(
            a,
        ).len() + spec_cleaned(b).len(),
    decreases b.len(),
{
    hide(space_first);
    hide(spec_replaced);
    hide(spec_bidi);
    if b.len() == 0 {
        assert(a + b =~= a);
        assert(!space_first(b)) by {
            reveal(space_first);
        }
        assert(spec_cleaned(a) + spec_cleaned(b) =~= spec_cleaned(a));
    } else {
        let shorter = b.drop_last();
        let c = b.last();
        assert((a + b).drop_last() =~= a + shorter);
        assert((a + b).last() == c);
        lemma_cleaned_joined(a, shorter);
        assert(!spec_bidi(' ') && !spec_replaced(' ')) by {
            reveal(spec_bidi);
            reveal(spec_replaced);
        }
        lemma_space_first_step(b);
        lemma_cleaned_blank(shorter);
        assert(forall|k: int| 0 <= k < shorter.len() ==> #[trigger] b[k] == shorter[k]);
        assert((spec_cleaned(a) + spec_cleaned(shorter)).push('_') =~= spec_cleaned(a)
            + spec_cleaned(shorter).push('_'));
        assert((spec_cleaned(a) + spec_cleaned(shorter)).push(c) =~= spec_cleaned(a) + spec_cleaned(
            shorter,
        ).push(c));
    }
}

/// Cleaning goes character by character: a cleaned name is the beginning of
/// what any longer name gives, and two names cleaned and joined are the joined
/// names cleaned, unless something stands in the first one's cleaned form and
/// only bidirectional controls stand before a space in the second; the joined
/// names then give more.
proof fn lemma_cleaned_concat(a: Seq<char>, b: Seq<char>)
    ensures
        spec_cleaned(a).is_prefix_of(spec_cleaned(a + b)),
        ({
            let space_first = exists|n: int|
                0 <= n < b.len() && #[trigger] b[n] == ' ' && forall|k: int|
                    0 <= k < n ==> spec_bidi(#[trigger] b[k]);
            &&& spec_cleaned(a).len() == 0 || !space_first ==> spec_cleaned(a + b) == spec_cleaned(
                a,
            ) + spec_cleaned(b)
            &&& spec_cleaned(a).len() > 0 && space_first ==> spec_cleaned(a + b).len()
                > spec_cleaned(a).len() + spec_cleaned(b).len()
        }),
{
    lemma_cleaned_joined(a, b);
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

/// The extension a name gets is listed for what was sniffed and is in small
/// letters; its characters stay in a name; and it has at most four.
proof fn lemma_own_extension(mime: Option<MimeKey>)
    ensures
        ({
            let own = spec_own_extension(mime);
            &&& spec_folded(own) == own
            &&& spec_listed(mime, own)
            &&& forall|k: int| 0 <= k < own.len() ==> spec_plain(#[trigger] own[k]) && own[k] != '.'
            &&& 1 <= own.len() <= 4
        }),
{
    let own = spec_own_extension(mime);
    lemma_listed_chars(mime, own);
    assert(spec_folded(own) =~= own);
    match mime {
        Some(MimeKey::Jpeg) => reveal_strlit("jpg"),
        Some(MimeKey::Png) => reveal_strlit("png"),
        Some(MimeKey::Gif) => reveal_strlit("gif"),
        Some(MimeKey::Webp) => reveal_strlit("webp"),
        Some(MimeKey::Heic) => reveal_strlit("heic"),
        Some(MimeKey::Avif) => reveal_strlit("avif"),
        Some(MimeKey::Mp4) => reveal_strlit("mp4"),
        Some(MimeKey::Webm) => reveal_strlit("webm"),
        Some(MimeKey::QuickTime) => reveal_strlit("mov"),
        Some(MimeKey::Ogg) => reveal_strlit("ogg"),
        Some(MimeKey::Mp3) => reveal_strlit("mp3"),
        Some(MimeKey::M4a) => reveal_strlit("m4a"),
        Some(MimeKey::Flac) => reveal_strlit("flac"),
        Some(MimeKey::Wav) => reveal_strlit("wav"),
        Some(MimeKey::Pdf) => reveal_strlit("pdf"),
        Some(MimeKey::Zip) => reveal_strlit("zip"),
        Some(MimeKey::Text) | Some(MimeKey::Svg) => reveal_strlit("txt"),
        None => reveal_strlit("bin"),
    }
}

/// Whether a character is a small ASCII letter or a digit.
spec fn small_or_digit(c: char) -> bool {
    ('a' <= c && c <= 'z') || ('0' <= c && c <= '9')
}

/// Whether an extension has one to eight characters, each a small ASCII
/// letter or a digit.
spec fn well_formed(ext: Seq<char>) -> bool {
    &&& 1 <= ext.len() <= 8
    &&& forall|k: int| 0 <= k < ext.len() ==> small_or_digit(#[trigger] ext[k])
}

/// The characters of the extensions `spec_written_extension` lists.
proof fn lemma_written_chars(ext: Seq<char>)
    requires
        spec_written_extension(ext),
    ensures
        well_formed(ext),
{
    if ext == "txt"@ {
        reveal_strlit("txt");
    } else if ext == "md"@ {
        reveal_strlit("md");
    } else if ext == "markdown"@ {
        reveal_strlit("markdown");
    } else if ext == "csv"@ {
        reveal_strlit("csv");
    } else if ext == "tsv"@ {
        reveal_strlit("tsv");
    } else if ext == "log"@ {
        reveal_strlit("log");
    } else if ext == "json"@ {
        reveal_strlit("json");
    } else if ext == "jsonl"@ {
        reveal_strlit("jsonl");
    } else if ext == "yaml"@ {
        reveal_strlit("yaml");
    } else if ext == "yml"@ {
        reveal_strlit("yml");
    } else if ext == "toml"@ {
        reveal_strlit("toml");
    } else if ext == "cfg"@ {
        reveal_strlit("cfg");
    } else if ext == "conf"@ {
        reveal_strlit("conf");
    } else if ext == "srt"@ {
        reveal_strlit("srt");
    } else if ext == "vtt"@ {
        reveal_strlit("vtt");
    } else if ext == "ics"@ {
        reveal_strlit("ics");
    } else if ext == "vcf"@ {
        reveal_strlit("vcf");
    } else if ext == "tex"@ {
        reveal_strlit("tex");
    } else if ext == "bib"@ {
        reveal_strlit("bib");
    } else if ext == "diff"@ {
        reveal_strlit("diff");
    } else if ext == "patch"@ {
        reveal_strlit("patch");
    } else if ext == "asc"@ {
        reveal_strlit("asc");
    } else if ext == "rtf"@ {
        reveal_strlit("rtf");
    }
}

/// The characters of the extensions `spec_source_extension` lists.
proof fn lemma_source_chars(ext: Seq<char>)
    requires
        spec_source_extension(ext),
    ensures
        well_formed(ext),
{
    if ext == "rs"@ {
        reveal_strlit("rs");
    } else if ext == "c"@ {
        reveal_strlit("c");
    } else if ext == "h"@ {
        reveal_strlit("h");
    } else if ext == "cpp"@ {
        reveal_strlit("cpp");
    } else if ext == "hpp"@ {
        reveal_strlit("hpp");
    } else if ext == "cc"@ {
        reveal_strlit("cc");
    } else if ext == "go"@ {
        reveal_strlit("go");
    } else if ext == "java"@ {
        reveal_strlit("java");
    } else if ext == "kt"@ {
        reveal_strlit("kt");
    } else if ext == "swift"@ {
        reveal_strlit("swift");
    } else if ext == "css"@ {
        reveal_strlit("css");
    } else if ext == "sql"@ {
        reveal_strlit("sql");
    } else if ext == "obj"@ {
        reveal_strlit("obj");
    } else if ext == "stl"@ {
        reveal_strlit("stl");
    }
}

/// The characters of the extensions `spec_packed_extension` lists.
proof fn lemma_packed_chars(ext: Seq<char>)
    requires
        spec_packed_extension(ext),
    ensures
        well_formed(ext),
{
    if ext == "bin"@ {
        reveal_strlit("bin");
    } else if ext == "dat"@ {
        reveal_strlit("dat");
    } else if ext == "doc"@ {
        reveal_strlit("doc");
    } else if ext == "xls"@ {
        reveal_strlit("xls");
    } else if ext == "ppt"@ {
        reveal_strlit("ppt");
    } else if ext == "7z"@ {
        reveal_strlit("7z");
    } else if ext == "rar"@ {
        reveal_strlit("rar");
    } else if ext == "gz"@ {
        reveal_strlit("gz");
    } else if ext == "tgz"@ {
        reveal_strlit("tgz");
    } else if ext == "bz2"@ {
        reveal_strlit("bz2");
    } else if ext == "xz"@ {
        reveal_strlit("xz");
    } else if ext == "zst"@ {
        reveal_strlit("zst");
    } else if ext == "tar"@ {
        reveal_strlit("tar");
    } else if ext == "lz4"@ {
        reveal_strlit("lz4");
    }
}

/// The characters of the extensions `spec_recorded_extension` lists.
proof fn lemma_recorded_chars(ext: Seq<char>)
    requires
        spec_recorded_extension(ext),
    ensures
        well_formed(ext),
{
    if ext == "mkv"@ {
        reveal_strlit("mkv");
    } else if ext == "avi"@ {
        reveal_strlit("avi");
    } else if ext == "flv"@ {
        reveal_strlit("flv");
    } else if ext == "mpg"@ {
        reveal_strlit("mpg");
    } else if ext == "mpeg"@ {
        reveal_strlit("mpeg");
    } else if ext == "m2ts"@ {
        reveal_strlit("m2ts");
    } else if ext == "3gp"@ {
        reveal_strlit("3gp");
    } else if ext == "3g2"@ {
        reveal_strlit("3g2");
    } else if ext == "ts"@ {
        reveal_strlit("ts");
    } else if ext == "aac"@ {
        reveal_strlit("aac");
    } else if ext == "mid"@ {
        reveal_strlit("mid");
    } else if ext == "amr"@ {
        reveal_strlit("amr");
    } else if ext == "aiff"@ {
        reveal_strlit("aiff");
    } else if ext == "ape"@ {
        reveal_strlit("ape");
    } else if ext == "bmp"@ {
        reveal_strlit("bmp");
    } else if ext == "tif"@ {
        reveal_strlit("tif");
    } else if ext == "tiff"@ {
        reveal_strlit("tiff");
    } else if ext == "ico"@ {
        reveal_strlit("ico");
    } else if ext == "psd"@ {
        reveal_strlit("psd");
    } else if ext == "cr2"@ {
        reveal_strlit("cr2");
    } else if ext == "nef"@ {
        reveal_strlit("nef");
    } else if ext == "arw"@ {
        reveal_strlit("arw");
    } else if ext == "dng"@ {
        reveal_strlit("dng");
    } else if ext == "exr"@ {
        reveal_strlit("exr");
    } else if ext == "hdr"@ {
        reveal_strlit("hdr");
    } else if ext == "jxl"@ {
        reveal_strlit("jxl");
    }
}

/// The characters of the extensions `spec_other_extension` lists.
proof fn lemma_other_chars(ext: Seq<char>)
    requires
        spec_other_extension(ext),
    ensures
        well_formed(ext),
{
    if ext == "ttf"@ {
        reveal_strlit("ttf");
    } else if ext == "otf"@ {
        reveal_strlit("otf");
    } else if ext == "woff"@ {
        reveal_strlit("woff");
    } else if ext == "woff2"@ {
        reveal_strlit("woff2");
    } else if ext == "sqlite"@ {
        reveal_strlit("sqlite");
    } else if ext == "db"@ {
        reveal_strlit("db");
    } else if ext == "parquet"@ {
        reveal_strlit("parquet");
    } else if ext == "blend"@ {
        reveal_strlit("blend");
    } else if ext == "gltf"@ {
        reveal_strlit("gltf");
    } else if ext == "glb"@ {
        reveal_strlit("glb");
    } else if ext == "pcap"@ {
        reveal_strlit("pcap");
    } else if ext == "pcapng"@ {
        reveal_strlit("pcapng");
    } else if ext == "gpg"@ {
        reveal_strlit("gpg");
    } else if ext == "sig"@ {
        reveal_strlit("sig");
    }
}

/// The characters of the extensions a type is known by.
proof fn lemma_type_chars(mime: MimeKey, ext: Seq<char>)
    requires
        spec_type_extension(mime, ext),
    ensures
        well_formed(ext),
{
    match mime {
        MimeKey::Jpeg => {
            reveal_strlit("jpg");
            reveal_strlit("jpeg");
            reveal_strlit("jpe");
            reveal_strlit("jfif");
        },
        MimeKey::Png => {
            reveal_strlit("png");
            reveal_strlit("apng");
        },
        MimeKey::Gif => {
            reveal_strlit("gif");
        },
        MimeKey::Webp => {
            reveal_strlit("webp");
        },
        MimeKey::Heic => {
            reveal_strlit("heic");
            reveal_strlit("heif");
            reveal_strlit("hif");
        },
        MimeKey::Avif => {
            reveal_strlit("avif");
        },
        MimeKey::Mp4 => {
            reveal_strlit("mp4");
            reveal_strlit("m4v");
        },
        MimeKey::Webm => {
            reveal_strlit("webm");
            reveal_strlit("weba");
        },
        MimeKey::QuickTime => {
            reveal_strlit("mov");
            reveal_strlit("qt");
        },
        MimeKey::Ogg => {
            reveal_strlit("ogg");
            reveal_strlit("oga");
            reveal_strlit("ogv");
            reveal_strlit("opus");
        },
        MimeKey::Mp3 => {
            reveal_strlit("mp3");
        },
        MimeKey::M4a => {
            reveal_strlit("m4a");
            reveal_strlit("m4b");
        },
        MimeKey::Flac => {
            reveal_strlit("flac");
        },
        MimeKey::Wav => {
            reveal_strlit("wav");
            reveal_strlit("wave");
        },
        MimeKey::Pdf => {
            reveal_strlit("pdf");
            reveal_strlit("ai");
        },
        MimeKey::Zip => {
            reveal_strlit("zip");
            reveal_strlit("docx");
            reveal_strlit("xlsx");
            reveal_strlit("pptx");
            reveal_strlit("odt");
            reveal_strlit("ods");
            reveal_strlit("odp");
            reveal_strlit("odg");
            reveal_strlit("epub");
            reveal_strlit("cbz");
            reveal_strlit("3mf");
        },
        MimeKey::Text | MimeKey::Svg => {
            if spec_written_extension(ext) {
                lemma_written_chars(ext);
            } else {
                lemma_source_chars(ext);
            }
        },
    }
}

/// Every extension listed has one to eight characters, each a small ASCII
/// letter or a digit, and one listed for a type is listed for none too.
proof fn lemma_listed_chars(mime: Option<MimeKey>, ext: Seq<char>)
    ensures
        spec_listed(mime, ext) ==> well_formed(ext),
{
    if spec_listed(mime, ext) {
        if mime is Some {
            lemma_type_chars(mime->0, ext);
        } else if spec_packed_extension(ext) {
            lemma_packed_chars(ext);
        } else if spec_recorded_extension(ext) {
            lemma_recorded_chars(ext);
        } else if spec_other_extension(ext) {
            lemma_other_chars(ext);
        } else {
            lemma_type_chars(choose|any: MimeKey| spec_type_extension(any, ext), ext);
        }
    }
}

/// An extension that is listed once its capitals are small has one to eight
/// characters, none of them a full stop, all of them ASCII and one byte
/// each.
proof fn lemma_listed_ext(mime: Option<MimeKey>, ext: Seq<char>)
    requires
        spec_listed(mime, spec_folded(ext)),
    ensures
        1 <= ext.len() <= 8,
        forall|k: int|
            0 <= k < ext.len() ==> (#[trigger] ext[k]) != '.' && small_or_digit(spec_lower(ext[k])),
        vstd::utf8::is_ascii_chars(ext),
        vstd::utf8::encode_utf8(ext).len() == ext.len(),
        forall|k: int|
            0 <= k < ext.len() ==> #[trigger] vstd::utf8::encode_utf8(ext)[k] == ext[k] as u8,
{
    let folded = spec_folded(ext);
    lemma_listed_chars(mime, folded);
    assert forall|k: int| 0 <= k < ext.len() implies (#[trigger] ext[k]) != '.' && small_or_digit(
        spec_lower(ext[k]),
    ) && '\0' <= ext[k] <= '\u{7f}' by {
        assert(small_or_digit(folded[k]));
    }
    vstd::utf8::is_ascii_chars_encode_utf8(ext);
}

/// A name whose UTF-8 form ends, in any ASCII case, in a full stop and a
/// word without one has that word for its extension, in small letters. The
/// name is given as what stands before its last full stop and its extension.
proof fn lemma_ends_in_word(
    mime: Option<MimeKey>,
    stem: Seq<char>,
    ext: Seq<char>,
    dotted: Seq<u8>,
    word: Seq<char>,
)
    requires
        spec_listed(mime, spec_folded(ext)),
        ends_folded(vstd::utf8::encode_utf8((stem + seq!['.']) + ext), dotted),
        dotted.len() == word.len() + 1,
        dotted[0] == 0x2e,
        forall|k: int|
            #![trigger word[k]]
            0 <= k < word.len() ==> (small_or_digit(word[k]) || word[k] == '-') && dotted[k + 1]
                == word[k] as u8,
    ensures
        spec_folded(ext) == word,
{
    lemma_listed_ext(mime, ext);
    lemma_name_bytes(stem, ext);
    let name = vstd::utf8::encode_utf8((stem + seq!['.']) + ext);
    let dot = vstd::utf8::encode_utf8(stem).len() as int;
    let start = name.len() - dotted.len();
    crate::network::lemma_ends_folded(name, dotted);
    let tail = name.subrange(start, name.len() as int);
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(tail, dotted);
    assert(tail[0] == name[start]);
    if start > dot {
        assert(name[start] == ext[start - dot - 1] as u8);
    } else if start < dot {
        assert(tail[dot - start] == name[dot]);
        assert(word[dot - start - 1] as u8 == dotted[dot - start]);
    }
    assert forall|k: int| 0 <= k < ext.len() implies #[trigger] spec_folded(ext)[k] == word[k] by {
        assert(tail[k + 1] == name[dot + 1 + k]);
        assert(name[dot + 1 + k] == ext[k] as u8);
        assert(dotted[k + 1] == word[k] as u8);
    }
    assert(spec_folded(ext) =~= word);
}

/// The UTF-8 form of a name, by what stands before its last full stop and its
/// extension.
proof fn lemma_name_bytes(stem: Seq<char>, ext: Seq<char>)
    ensures
        ({
            let name = vstd::utf8::encode_utf8((stem + seq!['.']) + ext);
            let head = vstd::utf8::encode_utf8(stem);
            let tail = vstd::utf8::encode_utf8(ext);
            &&& name == (head + seq![0x2eu8]) + tail
        }),
{
    vstd::utf8::encode_utf8_concat(stem + seq!['.'], ext);
    vstd::utf8::encode_utf8_concat(stem, seq!['.']);
    vstd::utf8::is_ascii_chars_encode_utf8(seq!['.']);
    assert(vstd::utf8::encode_utf8(seq!['.']) =~= seq![0x2eu8]);
}

/// AT-37, over a name's two parts: a name that ends in a full stop and an
/// extension that is listed is none the shell interprets, and is its own
/// trimmed form. And how many bytes it has.
proof fn lemma_listed_ending(mime: Option<MimeKey>, stem: Seq<char>, ext: Seq<char>)
    requires
        spec_listed(mime, spec_folded(ext)),
    ensures
        ({
            let name = vstd::utf8::encode_utf8((stem + seq!['.']) + ext);
            &&& !spec_shell_interpreted(name)
            &&& spec_trimmed(name) == name
            &&& name.len() == vstd::utf8::encode_utf8(stem).len() + 1 + ext.len()
        }),
{
    let name = vstd::utf8::encode_utf8((stem + seq!['.']) + ext);
    lemma_name_bytes(stem, ext);
    lemma_listed_ext(mime, ext);
    assert(name.last() == ext.last() as u8);
    assert(spec_trimmed(name) == name);
    lemma_at35_left_out_on_purpose(mime);
    if ends_folded(name, dot_lnk()) {
        reveal_strlit("lnk");
        lemma_ends_in_word(mime, stem, ext, dot_lnk(), "lnk"@);
    }
    if ends_folded(name, dot_url()) {
        reveal_strlit("url");
        lemma_ends_in_word(mime, stem, ext, dot_url(), "url"@);
    }
    if ends_folded(name, dot_library_ms()) {
        reveal_strlit("library-ms");
        lemma_ends_in_word(mime, stem, ext, dot_library_ms(), "library-ms"@);
    }
    if ends_folded(name, dot_searchconnector_ms()) {
        reveal_strlit("searchconnector-ms");
        lemma_ends_in_word(mime, stem, ext, dot_searchconnector_ms(), "searchconnector-ms"@);
    }
    if ends_folded(name, dot_scf()) {
        reveal_strlit("scf");
        lemma_ends_in_word(mime, stem, ext, dot_scf(), "scf"@);
    }
    if ends_folded(name, dot_desktop()) {
        reveal_strlit("desktop");
        lemma_ends_in_word(mime, stem, ext, dot_desktop(), "desktop"@);
    }
    if ends_folded(name, dot_pif()) {
        reveal_strlit("pif");
        lemma_ends_in_word(mime, stem, ext, dot_pif(), "pif"@);
    }
    if ends_folded(name, dot_website()) {
        reveal_strlit("website");
        lemma_ends_in_word(mime, stem, ext, dot_website(), "website"@);
    }
    if ends_folded(name, dot_theme()) {
        reveal_strlit("theme");
        lemma_ends_in_word(mime, stem, ext, dot_theme(), "theme"@);
    }
    if ends_folded(name, dot_search_ms()) {
        reveal_strlit("search-ms");
        lemma_ends_in_word(mime, stem, ext, dot_search_ms(), "search-ms"@);
    }
    if ends_folded(name, dot_appref_ms()) {
        reveal_strlit("appref-ms");
        lemma_ends_in_word(mime, stem, ext, dot_appref_ms(), "appref-ms"@);
    }
    if ends_folded(name, dot_webloc()) {
        reveal_strlit("webloc");
        lemma_ends_in_word(mime, stem, ext, dot_webloc(), "webloc"@);
    }
    if ends_folded(name, dot_inetloc()) {
        reveal_strlit("inetloc");
        lemma_ends_in_word(mime, stem, ext, dot_inetloc(), "inetloc"@);
    }
}

/// The extension of a name given by its two parts: where the last full stop
/// is, and what follows it when that is not the first character.
proof fn lemma_ext(stem: Seq<char>, ext: Seq<char>)
    requires
        forall|k: int| 0 <= k < ext.len() ==> #[trigger] ext[k] != '.',
    ensures
        spec_last_dot((stem + seq!['.']) + ext) == Some(stem.len() as int),
        spec_name_extension((stem + seq!['.']) + ext) == if stem.len() > 0 {
            ext
        } else {
            Seq::<char>::empty()
        },
{
    let name = (stem + seq!['.']) + ext;
    lemma_last_dot(name);
    assert(name[stem.len() as int] == '.');
    let at = spec_last_dot(name)->0;
    if at > stem.len() {
        assert(name[at] == ext[at - stem.len() - 1]);
    }
    assert(name.subrange(at + 1, name.len() as int) =~= ext);
}

/// A name's extension, in small letters, after one character more.
proof fn lemma_extension_step(name: Seq<char>, c: char)
    ensures
        ({
            let next = name.push(c);
            let ext = spec_folded(spec_name_extension(name));
            let dotted = spec_last_dot(name) matches Some(at) && at > 0;
            &&& c == '.' ==> {
                &&& spec_last_dot(next) == Some(name.len() as int)
                &&& spec_folded(spec_name_extension(next)) == Seq::<char>::empty()
            }
            &&& c != '.' ==> {
                &&& spec_last_dot(next) == spec_last_dot(name)
                &&& spec_folded(spec_name_extension(next)) == if dotted {
                    ext.push(spec_lower(c))
                } else {
                    ext
                }
            }
        }),
{
    let next = name.push(c);
    lemma_last_dot(name);
    assert(next.drop_last() =~= name);
    if c == '.' {
        assert(spec_folded(spec_name_extension(next)) =~= Seq::<char>::empty());
    } else if spec_last_dot(name) is Some && spec_last_dot(name)->0 > 0 {
        let at = spec_last_dot(name)->0;
        assert(next.subrange(at + 1, next.len() as int) =~= name.subrange(
            at + 1,
            name.len() as int,
        ).push(c));
        assert(spec_folded(spec_name_extension(next)) =~= spec_folded(
            spec_name_extension(name),
        ).push(spec_lower(c)));
    }
}

/// A full stop and anything after a name change nothing in whether it is a
/// device name.
proof fn lemma_reserved_append(name: Seq<char>, rest: Seq<char>)
    ensures
        spec_reserved(name + (seq!['.'] + rest)) == spec_reserved(name),
{
    lemma_until_dot_append(name, rest);
}

/// The first byte of a name is a full stop's exactly when its first character
/// is one, and a name has a byte when it has a character.
proof fn lemma_first_byte(name: Seq<char>)
    ensures
        ({
            let bytes = vstd::utf8::encode_utf8(name);
            &&& bytes.len() > 0 <==> name.len() > 0
            &&& name.len() > 0 ==> (bytes[0] == 0x2e <==> name[0] == '.')
        }),
{
    let bytes = vstd::utf8::encode_utf8(name);
    if name.len() > 0 {
        lemma_encode_front(name, 0);
        assert(name.subrange(0, name.len() as int) =~= name);
        let c = name[0] as u32;
        assert(c <= 0x7f ==> c & 0x7f == c) by (bit_vector);
        assert(0xc0u8 | ((c >> 6u32) & 0x1f) as u8 >= 0xc0) by (bit_vector);
        assert(0xe0u8 | ((c >> 12u32) & 0x0f) as u8 >= 0xc0) by (bit_vector);
        assert(0xf0u8 | ((c >> 18u32) & 0x7) as u8 >= 0xc0) by (bit_vector);
        assert(bytes[0] == vstd::utf8::encode_scalar(c)[0]);
    }
}

/// A name that is not blank has a character.
proof fn lemma_not_blank(name: Seq<char>)
    requires
        spec_trimmed(vstd::utf8::encode_utf8(name)).len() > 0,
    ensures
        name.len() > 0,
{
    lemma_first_byte(name);
}

/// A plain first character that is no space stays the first through the
/// cleaning.
proof fn lemma_cleaned_front(name: Seq<char>)
    requires
        name.len() > 0,
        spec_plain(name[0]),
        name[0] != ' ',
    ensures
        spec_cleaned(name).len() > 0,
        spec_cleaned(name)[0] == name[0],
{
    lemma_at27_cleaning(seq![name[0]], name.drop_first(), name[0]);
    assert(seq![name[0]] + name.drop_first() =~= name);
}

/// The cut keeps a name's first character, before the extension it keeps.
proof fn lemma_cut_front(name: Seq<char>)
    requires
        name.len() > 0,
    ensures
        spec_cut(name).len() > 0,
        spec_cut(name)[0] == name[0],
        vstd::utf8::encode_utf8(name).len() > 240 ==> spec_cut(name).len() > spec_kept_extension(
            name,
        ).len(),
{
    if vstd::utf8::encode_utf8(name).len() > 240 {
        let ext = spec_kept_extension(name);
        let first = name.subrange(0, 1);
        lemma_at29_the_extension_kept(name);
        lemma_at29_the_cut(name, first);
        lemma_encode_front(first, 0);
        assert(first.subrange(1, 1) =~= Seq::<char>::empty());
        assert(first.subrange(0, 1) =~= first);
        vstd::utf8::encode_utf8_concat(first, ext);
        assert(name.subrange(0, name.len() - ext.len()).subrange(0, 1) =~= first);
        let cut = spec_cut(name);
        let stem = cut.len() - ext.len();
        assert(cut.subrange(0, stem)[0] == name.subrange(0, stem)[0]);
    }
}

/// A name kept from being a device name begins with a full stop exactly when
/// the name does, and is then the name.
proof fn lemma_unreserved_front(name: Seq<char>)
    requires
        name.len() > 0,
    ensures
        spec_unreserved(name).len() > 0,
        spec_unreserved(name)[0] == '.' <==> name[0] == '.',
        name[0] == '.' ==> spec_unreserved(name) == name,
{
    if name[0] == '.' {
        lemma_base(name, 0, 0);
    }
}

/// No neutral name begins with a full stop.
proof fn lemma_neutral_front(sniffed: Sniffed)
    ensures
        spec_neutral(spec_taken_for(sniffed)).len() > 0,
        spec_neutral(spec_taken_for(sniffed))[0] != '.',
{
    lemma_neutral_parts(sniffed);
}

/// No saved name begins with a space (AT-40).
proof fn lemma_saved_name_front(sniffed: Sniffed, offered: Seq<char>)
    ensures
        spec_saved_name(sniffed, offered)[0] != ' ',
{
    let cleaned = spec_cleaned(offered);
    let cut = spec_cut(cleaned);
    if spec_trimmed(vstd::utf8::encode_utf8(cut)).len() == 0 {
        lemma_neutral_parts(sniffed);
        reveal_strlit("image");
        reveal_strlit("video");
        reveal_strlit("audio");
        reveal_strlit("voice-message");
        reveal_strlit("file");
    } else {
        lemma_not_blank(cut);
        if cleaned.len() == 0 {
            assert(vstd::utf8::encode_utf8(cleaned) =~= Seq::<u8>::empty());
        }
        lemma_cleaned_blank(offered);
        lemma_cut_front(cleaned);
    }
}

/// AT-38, over any name: an extension of at most 15 bytes is the extension of
/// the cut name.
proof fn lemma_cut_extension(name: Seq<char>)
    requires
        0 < spec_name_extension(name).len(),
        vstd::utf8::encode_utf8(spec_name_extension(name)).len() <= 15,
    ensures
        spec_name_extension(spec_cut(name)) == spec_name_extension(name),
{
    let ext = spec_name_extension(name);
    lemma_last_dot(name);
    let at = spec_last_dot(name)->0;
    let kept = name.subrange(at, name.len() as int);
    lemma_encode_front(name, at);
    assert(kept =~= (Seq::<char>::empty() + seq!['.']) + ext);
    lemma_name_bytes(Seq::<char>::empty(), ext);
    assert(vstd::utf8::encode_utf8(Seq::<char>::empty()) =~= Seq::<u8>::empty());
    if vstd::utf8::encode_utf8(name).len() > 240 {
        assert(spec_kept_extension(name) == kept);
        lemma_cut_front(name);
        lemma_at29_the_cut(name, Seq::<char>::empty());
        let cut = spec_cut(name);
        let stem = cut.subrange(0, cut.len() - kept.len());
        assert(cut =~= stem + kept);
        assert(cut =~= (stem + seq!['.']) + ext);
        lemma_ext(stem, ext);
    }
}

/// The saved name's extension is listed for what was sniffed, and a saved
/// name that begins with a full stop ends in the type's own (AT-36, AT-37).
proof fn lemma_saved_name_is_listed(sniffed: Sniffed, offered: Seq<char>)
    ensures
        ({
            let saved = spec_saved_name(sniffed, offered);
            let own = spec_own_extension(sniffed.mime);
            &&& spec_listed(sniffed.mime, spec_folded(spec_name_extension(saved)))
            &&& saved.len() > 0 && saved[0] == '.' ==> (seq!['.'] + own).is_suffix_of(saved)
        }),
{
    let cut = spec_cut(spec_cleaned(offered));
    let saved = spec_saved_name(sniffed, offered);
    if spec_trimmed(vstd::utf8::encode_utf8(cut)).len() == 0 {
        lemma_neutral(sniffed);
        lemma_neutral_front(sniffed);
    } else {
        let kept = spec_unreserved(cut);
        let own = spec_own_extension(sniffed.mime);
        lemma_not_blank(cut);
        lemma_extended(sniffed, kept);
        if saved[0] == '.' {
            assert(kept[0] == saved[0]);
            assert(saved.subrange(saved.len() - own.len() - 1, saved.len() as int) =~= seq!['.']
                + own);
        }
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
    hide(spec_listed);
    hide(spec_shell_interpreted);
    hide(spec_reserved);
    let own = spec_own_extension(sniffed.mime);
    let extended = spec_extended(sniffed, name);
    assert(name.subrange(0, name.len() as int) =~= name);
    if extended == name {
        lemma_at37_no_listed_extension_is_interpreted(sniffed.mime, name);
    } else {
        lemma_own_extension(sniffed.mime);
        lemma_listed_ending(sniffed.mime, name, own);
        lemma_ext(name, own);
        lemma_reserved_append(name, own);
        assert(extended =~= name + (seq!['.'] + own));
        assert(extended.subrange(0, name.len() as int) =~= name);
        if forall|k: int| 0 <= k < name.len() ==> spec_plain(#[trigger] name[k]) {
            assert forall|k: int| 0 <= k < extended.len() implies spec_plain(
                #[trigger] extended[k],
            ) by {
                if k > name.len() {
                    assert(extended[k] == own[k - name.len() - 1]);
                }
            }
        }
    }
}

/// A name of plain ASCII characters, no longer than the cut, with a
/// character that is neither a full stop nor a space first or second, that
/// no device's name begins, goes through the cleaning, the cut and the check
/// for a device name as it is.
proof fn lemma_plain_value(sniffed: Sniffed, name: Seq<char>, dot: int)
    requires
        2 <= name.len() <= 240,
        forall|k: int|
            0 <= k < name.len() ==> spec_plain(#[trigger] name[k]) && name[k] <= '\u{7e}',
        0 <= dot <= name.len(),
        forall|k: int| 0 <= k < dot ==> #[trigger] name[k] != '.' && name[k] != ' ',
        dot == name.len() || name[dot] == '.',
        name[0] == '.' ==> name[1] != '.' && name[1] != ' ',
        dot == 3 ==> name[1] == 'p',
        dot == 4 ==> !spec_port_digit(name[3]),
    ensures
        spec_saved_name(sniffed, name) == spec_extended(sniffed, name),
{
    lemma_cleaned(name);
    assert(vstd::utf8::is_ascii_chars(name));
    vstd::utf8::is_ascii_chars_encode_utf8(name);
    lemma_base(name, dot, dot);
    let bytes = vstd::utf8::encode_utf8(name);
    assert(bytes[0] == name[0] as u8);
    assert(bytes[1] == name[1] as u8);
    lemma_trimmed_has(
        bytes,
        if name[0] == '.' {
            1
        } else {
            0
        },
    );
}

/// Bytes of which one is neither a dot nor a space are not blank.
proof fn lemma_trimmed_has(name: Seq<u8>, at: int)
    requires
        0 <= at < name.len(),
        name[at] != 0x2e,
        name[at] != 0x20,
    ensures
        spec_trimmed(name).len() > 0,
    decreases name.len(),
{
    if name.last() == 0x2eu8 || name.last() == 0x20u8 {
        lemma_trimmed_has(name.drop_last(), at);
    }
}

/// AT-36: `photo.jpeg` sniffed as Jpeg.
proof fn lemma_value_photo_jpeg_as_jpeg(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Jpeg) }, "photo.jpeg"@)
            == "photo.jpeg"@,
{
    // `photo.jpeg`
    reveal_strlit("photo.jpeg");
    reveal_strlit("photo");
    reveal_strlit("jpeg");
    lemma_ext("photo"@, "jpeg"@);
    assert("photo.jpeg"@ =~= ("photo"@ + seq!['.']) + "jpeg"@);
    assert(spec_folded("jpeg"@) =~= "jpeg"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Jpeg) }, "photo.jpeg"@, 5);
}

/// AT-36: `report.docx` sniffed as Zip.
proof fn lemma_value_report_docx_as_zip(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Zip) }, "report.docx"@)
            == "report.docx"@,
{
    // `report.docx`
    reveal_strlit("report.docx");
    reveal_strlit("report");
    reveal_strlit("docx");
    lemma_ext("report"@, "docx"@);
    assert("report.docx"@ =~= ("report"@ + seq!['.']) + "docx"@);
    assert(spec_folded("docx"@) =~= "docx"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Zip) }, "report.docx"@, 6);
}

/// AT-36: `notes.md` sniffed as Text.
proof fn lemma_value_notes_md_as_text(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "notes.md"@) == "notes.md"@,
{
    // `notes.md`
    reveal_strlit("notes.md");
    reveal_strlit("notes");
    reveal_strlit("md");
    lemma_ext("notes"@, "md"@);
    assert("notes.md"@ =~= ("notes"@ + seq!['.']) + "md"@);
    assert(spec_folded("md"@) =~= "md"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Text) }, "notes.md"@, 5);
}

/// AT-36: `setup.exe` sniffed as no type.
proof fn lemma_value_setup_exe_as_unknown(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: None }, "setup.exe"@) == "setup.exe.bin"@,
{
    // `setup.exe`
    reveal_strlit("setup.exe");
    reveal_strlit("setup");
    reveal_strlit("exe");
    lemma_ext("setup"@, "exe"@);
    assert("setup.exe"@ =~= ("setup"@ + seq!['.']) + "exe"@);
    assert(spec_folded("exe"@) =~= "exe"@);
    reveal_strlit("setup.exe.bin");
    reveal_strlit("bin");
    assert("setup.exe.bin"@ =~= ("setup.exe"@ + seq!['.']) + "bin"@);
    lemma_plain_value(Sniffed { stem, mime: None }, "setup.exe"@, 5);
}

/// AT-36: `photo.jpg.scr` sniffed as no type.
proof fn lemma_value_photo_jpg_scr_as_unknown(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: None }, "photo.jpg.scr"@) == "photo.jpg.scr.bin"@,
{
    // `photo.jpg.scr`
    reveal_strlit("photo.jpg.scr");
    reveal_strlit("photo.jpg");
    reveal_strlit("scr");
    lemma_ext("photo.jpg"@, "scr"@);
    assert("photo.jpg.scr"@ =~= ("photo.jpg"@ + seq!['.']) + "scr"@);
    assert(spec_folded("scr"@) =~= "scr"@);
    reveal_strlit("photo.jpg.scr.bin");
    reveal_strlit("bin");
    assert("photo.jpg.scr.bin"@ =~= ("photo.jpg.scr"@ + seq!['.']) + "bin"@);
    lemma_plain_value(Sniffed { stem, mime: None }, "photo.jpg.scr"@, 5);
}

/// AT-36: `.bashrc` sniffed as no type.
proof fn lemma_value_dot_bashrc_as_unknown(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: None }, ".bashrc"@) == ".bashrc.bin"@,
{
    // `.bashrc`
    reveal_strlit(".bashrc");
    lemma_last_dot(".bashrc"@);
    assert(spec_folded(Seq::<char>::empty()) =~= Seq::<char>::empty());
    reveal_strlit(".bashrc.bin");
    reveal_strlit("bin");
    assert(".bashrc.bin"@ =~= (".bashrc"@ + seq!['.']) + "bin"@);
    lemma_plain_value(Sniffed { stem, mime: None }, ".bashrc"@, 0);
}

/// AT-36: `photo.JPG` sniffed as Jpeg.
proof fn lemma_value_photo_jpg_as_jpeg(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Jpeg) }, "photo.JPG"@) == "photo.JPG"@,
{
    // `photo.JPG`
    reveal_strlit("photo.JPG");
    reveal_strlit("photo");
    reveal_strlit("JPG");
    lemma_ext("photo"@, "JPG"@);
    assert("photo.JPG"@ =~= ("photo"@ + seq!['.']) + "JPG"@);
    reveal_strlit("jpg");
    assert(spec_folded("JPG"@) =~= "jpg"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Jpeg) }, "photo.JPG"@, 5);
}

/// AT-36: `film.MkV` sniffed as no type.
proof fn lemma_value_film_mkv_as_unknown(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: None }, "film.MkV"@) == "film.MkV"@,
{
    // `film.MkV`
    reveal_strlit("film.MkV");
    reveal_strlit("film");
    reveal_strlit("MkV");
    lemma_ext("film"@, "MkV"@);
    assert("film.MkV"@ =~= ("film"@ + seq!['.']) + "MkV"@);
    reveal_strlit("mkv");
    assert(spec_folded("MkV"@) =~= "mkv"@);
    lemma_plain_value(Sniffed { stem, mime: None }, "film.MkV"@, 4);
}

/// AT-36: `photo.png` sniffed as Jpeg.
proof fn lemma_value_photo_png_as_jpeg(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Jpeg) }, "photo.png"@)
            == "photo.png.jpg"@,
{
    // `photo.png`
    reveal_strlit("photo.png");
    reveal_strlit("photo");
    reveal_strlit("png");
    lemma_ext("photo"@, "png"@);
    assert("photo.png"@ =~= ("photo"@ + seq!['.']) + "png"@);
    assert(spec_folded("png"@) =~= "png"@);
    reveal_strlit("photo.png.jpg");
    reveal_strlit("jpg");
    assert("photo.png.jpg"@ =~= ("photo.png"@ + seq!['.']) + "jpg"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Jpeg) }, "photo.png"@, 5);
}

/// AT-36: `page.html` sniffed as Text.
proof fn lemma_value_page_html_as_text(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "page.html"@)
            == "page.html.txt"@,
{
    // `page.html`
    reveal_strlit("page.html");
    reveal_strlit("page");
    reveal_strlit("html");
    lemma_ext("page"@, "html"@);
    assert("page.html"@ =~= ("page"@ + seq!['.']) + "html"@);
    assert(spec_folded("html"@) =~= "html"@);
    reveal_strlit("page.html.txt");
    reveal_strlit("txt");
    assert("page.html.txt"@ =~= ("page.html"@ + seq!['.']) + "txt"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Text) }, "page.html"@, 4);
}

/// AT-36: `drawing.svg` sniffed as Text.
proof fn lemma_value_drawing_svg_as_text(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "drawing.svg"@)
            == "drawing.svg.txt"@,
{
    // `drawing.svg`
    reveal_strlit("drawing.svg");
    reveal_strlit("drawing");
    reveal_strlit("svg");
    lemma_ext("drawing"@, "svg"@);
    assert("drawing.svg"@ =~= ("drawing"@ + seq!['.']) + "svg"@);
    assert(spec_folded("svg"@) =~= "svg"@);
    reveal_strlit("drawing.svg.txt");
    reveal_strlit("txt");
    assert("drawing.svg.txt"@ =~= ("drawing.svg"@ + seq!['.']) + "txt"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Text) }, "drawing.svg"@, 7);
}

/// AT-36: `app.apk` sniffed as Zip.
proof fn lemma_value_app_apk_as_zip(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Zip) }, "app.apk"@) == "app.apk.zip"@,
{
    // `app.apk`
    reveal_strlit("app.apk");
    reveal_strlit("app");
    reveal_strlit("apk");
    lemma_ext("app"@, "apk"@);
    assert("app.apk"@ =~= ("app"@ + seq!['.']) + "apk"@);
    assert(spec_folded("apk"@) =~= "apk"@);
    reveal_strlit("app.apk.zip");
    reveal_strlit("zip");
    assert("app.apk.zip"@ =~= ("app.apk"@ + seq!['.']) + "zip"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Zip) }, "app.apk"@, 3);
}

/// AT-36: `notes.md` sniffed as no type.
proof fn lemma_value_notes_md_as_unknown(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: None }, "notes.md"@) == "notes.md"@,
{
    // `notes.md`
    reveal_strlit("notes.md");
    reveal_strlit("notes");
    reveal_strlit("md");
    lemma_ext("notes"@, "md"@);
    assert("notes.md"@ =~= ("notes"@ + seq!['.']) + "md"@);
    assert(spec_folded("md"@) =~= "md"@);
    assert(spec_type_extension(MimeKey::Text, "md"@));
    lemma_plain_value(Sniffed { stem, mime: None }, "notes.md"@, 5);
}

/// AT-36: `a.tar.gz` sniffed as no type.
proof fn lemma_value_a_tar_gz_as_unknown(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: None }, "a.tar.gz"@) == "a.tar.gz"@,
{
    // `a.tar.gz`
    reveal_strlit("a.tar.gz");
    reveal_strlit("a.tar");
    reveal_strlit("gz");
    lemma_ext("a.tar"@, "gz"@);
    assert("a.tar.gz"@ =~= ("a.tar"@ + seq!['.']) + "gz"@);
    assert(spec_folded("gz"@) =~= "gz"@);
    lemma_plain_value(Sniffed { stem, mime: None }, "a.tar.gz"@, 1);
}

/// AT-36: `.tmux.conf` sniffed as Text.
proof fn lemma_value_dot_tmux_conf_as_text(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, ".tmux.conf"@)
            == ".tmux.conf.txt"@,
{
    // `.tmux.conf`
    reveal_strlit(".tmux.conf");
    reveal_strlit(".tmux");
    reveal_strlit("conf");
    lemma_ext(".tmux"@, "conf"@);
    assert(".tmux.conf"@ =~= (".tmux"@ + seq!['.']) + "conf"@);
    assert(spec_folded("conf"@) =~= "conf"@);
    reveal_strlit(".tmux.conf.txt");
    reveal_strlit("txt");
    assert(".tmux.conf.txt"@ =~= (".tmux.conf"@ + seq!['.']) + "txt"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Text) }, ".tmux.conf"@, 0);
}

/// AT-36: `.alacritty.toml` sniffed as Text.
proof fn lemma_value_dot_alacritty_toml_as_text(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, ".alacritty.toml"@)
            == ".alacritty.toml.txt"@,
{
    // `.alacritty.toml`
    reveal_strlit(".alacritty.toml");
    reveal_strlit(".alacritty");
    reveal_strlit("toml");
    lemma_ext(".alacritty"@, "toml"@);
    assert(".alacritty.toml"@ =~= (".alacritty"@ + seq!['.']) + "toml"@);
    assert(spec_folded("toml"@) =~= "toml"@);
    reveal_strlit(".alacritty.toml.txt");
    reveal_strlit("txt");
    assert(".alacritty.toml.txt"@ =~= (".alacritty.toml"@ + seq!['.']) + "txt"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Text) }, ".alacritty.toml"@, 0);
}

/// AT-36: `.yarnrc.yml` sniffed as Text.
proof fn lemma_value_dot_yarnrc_yml_as_text(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, ".yarnrc.yml"@)
            == ".yarnrc.yml.txt"@,
{
    // `.yarnrc.yml`
    reveal_strlit(".yarnrc.yml");
    reveal_strlit(".yarnrc");
    reveal_strlit("yml");
    lemma_ext(".yarnrc"@, "yml"@);
    assert(".yarnrc.yml"@ =~= (".yarnrc"@ + seq!['.']) + "yml"@);
    assert(spec_folded("yml"@) =~= "yml"@);
    reveal_strlit(".yarnrc.yml.txt");
    reveal_strlit("txt");
    assert(".yarnrc.yml.txt"@ =~= (".yarnrc.yml"@ + seq!['.']) + "txt"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Text) }, ".yarnrc.yml"@, 0);
}

/// AT-36: `.bashrc` sniffed as Text.
proof fn lemma_value_dot_bashrc_as_text(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, ".bashrc"@) == ".bashrc.txt"@,
{
    // `.bashrc`
    reveal_strlit(".bashrc");
    lemma_last_dot(".bashrc"@);
    assert(spec_folded(Seq::<char>::empty()) =~= Seq::<char>::empty());
    reveal_strlit(".bashrc.txt");
    reveal_strlit("txt");
    assert(".bashrc.txt"@ =~= (".bashrc"@ + seq!['.']) + "txt"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Text) }, ".bashrc"@, 0);
}

/// AT-36: `.notes.txt` sniffed as Text.
proof fn lemma_value_dot_notes_txt_as_text(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, ".notes.txt"@)
            == ".notes.txt.txt"@,
{
    // `.notes.txt`
    reveal_strlit(".notes.txt");
    reveal_strlit(".notes");
    reveal_strlit("txt");
    lemma_ext(".notes"@, "txt"@);
    assert(".notes.txt"@ =~= (".notes"@ + seq!['.']) + "txt"@);
    assert(spec_folded("txt"@) =~= "txt"@);
    reveal_strlit(".notes.txt.txt");
    reveal_strlit("txt");
    assert(".notes.txt.txt"@ =~= (".notes.txt"@ + seq!['.']) + "txt"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Text) }, ".notes.txt"@, 0);
}

/// AT-36: `tmux.conf` sniffed as Text.
proof fn lemma_value_tmux_conf_as_text(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "tmux.conf"@) == "tmux.conf"@,
{
    // `tmux.conf`
    reveal_strlit("tmux.conf");
    reveal_strlit("tmux");
    reveal_strlit("conf");
    lemma_ext("tmux"@, "conf"@);
    assert("tmux.conf"@ =~= ("tmux"@ + seq!['.']) + "conf"@);
    assert(spec_folded("conf"@) =~= "conf"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Text) }, "tmux.conf"@, 4);
}

/// AT-36: `.tmux.conf` sniffed as no type.
proof fn lemma_value_dot_tmux_conf_as_unknown(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: None }, ".tmux.conf"@) == ".tmux.conf.bin"@,
{
    // `.tmux.conf`
    reveal_strlit(".tmux.conf");
    reveal_strlit(".tmux");
    reveal_strlit("conf");
    lemma_ext(".tmux"@, "conf"@);
    assert(".tmux.conf"@ =~= (".tmux"@ + seq!['.']) + "conf"@);
    assert(spec_folded("conf"@) =~= "conf"@);
    reveal_strlit(".tmux.conf.bin");
    reveal_strlit("bin");
    assert(".tmux.conf.bin"@ =~= (".tmux.conf"@ + seq!['.']) + "bin"@);
    lemma_plain_value(Sniffed { stem, mime: None }, ".tmux.conf"@, 0);
}

/// AT-36: `voice.weba` sniffed as Webm.
proof fn lemma_value_voice_weba_as_webm(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Webm) }, "voice.weba"@)
            == "voice.weba"@,
{
    // `voice.weba`
    reveal_strlit("voice.weba");
    reveal_strlit("voice");
    reveal_strlit("weba");
    lemma_ext("voice"@, "weba"@);
    assert("voice.weba"@ =~= ("voice"@ + seq!['.']) + "weba"@);
    assert(spec_folded("weba"@) =~= "weba"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Webm) }, "voice.weba"@, 5);
}

/// AT-36: `clip.3gp` sniffed as no type.
proof fn lemma_value_clip_3gp_as_unknown(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: None }, "clip.3gp"@) == "clip.3gp"@,
{
    // `clip.3gp`
    reveal_strlit("clip.3gp");
    reveal_strlit("clip");
    reveal_strlit("3gp");
    lemma_ext("clip"@, "3gp"@);
    assert("clip.3gp"@ =~= ("clip"@ + seq!['.']) + "3gp"@);
    assert(spec_folded("3gp"@) =~= "3gp"@);
    lemma_plain_value(Sniffed { stem, mime: None }, "clip.3gp"@, 4);
}

/// AT-36: `song.m4a` sniffed as Mp4.
proof fn lemma_value_song_m4a_as_mp4(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Mp4) }, "song.m4a"@) == "song.m4a.mp4"@,
{
    // `song.m4a`
    reveal_strlit("song.m4a");
    reveal_strlit("song");
    reveal_strlit("m4a");
    lemma_ext("song"@, "m4a"@);
    assert("song.m4a"@ =~= ("song"@ + seq!['.']) + "m4a"@);
    assert(spec_folded("m4a"@) =~= "m4a"@);
    reveal_strlit("song.m4a.mp4");
    reveal_strlit("mp4");
    assert("song.m4a.mp4"@ =~= ("song.m4a"@ + seq!['.']) + "mp4"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Mp4) }, "song.m4a"@, 4);
}

/// AT-36: `track.gpx` sniffed as Text.
proof fn lemma_value_track_gpx_as_text(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "track.gpx"@)
            == "track.gpx.txt"@,
{
    // `track.gpx`
    reveal_strlit("track.gpx");
    reveal_strlit("track");
    reveal_strlit("gpx");
    lemma_ext("track"@, "gpx"@);
    assert("track.gpx"@ =~= ("track"@ + seq!['.']) + "gpx"@);
    assert(spec_folded("gpx"@) =~= "gpx"@);
    reveal_strlit("track.gpx.txt");
    reveal_strlit("txt");
    assert("track.gpx.txt"@ =~= ("track.gpx"@ + seq!['.']) + "txt"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Text) }, "track.gpx"@, 5);
}

/// AT-36: `photo` sniffed as Jpeg.
proof fn lemma_value_photo_as_jpeg(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Jpeg) }, "photo"@) == "photo.jpg"@,
{
    // `photo`
    reveal_strlit("photo");
    lemma_last_dot("photo"@);
    assert(spec_folded(Seq::<char>::empty()) =~= Seq::<char>::empty());
    lemma_listed_chars(Some(MimeKey::Jpeg), Seq::<char>::empty());
    reveal_strlit("photo.jpg");
    reveal_strlit("jpg");
    assert("photo.jpg"@ =~= ("photo"@ + seq!['.']) + "jpg"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Jpeg) }, "photo"@, 5);
}

/// AT-36: `.jpg` sniffed as Jpeg.
proof fn lemma_value_dot_jpg_as_jpeg(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Jpeg) }, ".jpg"@) == ".jpg.jpg"@,
{
    // `.jpg`
    reveal_strlit(".jpg");
    lemma_last_dot(".jpg"@);
    assert(spec_folded(Seq::<char>::empty()) =~= Seq::<char>::empty());
    reveal_strlit(".jpg.jpg");
    reveal_strlit("jpg");
    assert(".jpg.jpg"@ =~= (".jpg"@ + seq!['.']) + "jpg"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Jpeg) }, ".jpg"@, 0);
}

/// AT-36: `photo` sniffed as no type.
proof fn lemma_value_photo_as_unknown(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: None }, "photo"@) == "photo.bin"@,
{
    // `photo`
    reveal_strlit("photo");
    lemma_last_dot("photo"@);
    assert(spec_folded(Seq::<char>::empty()) =~= Seq::<char>::empty());
    lemma_listed_chars(None, Seq::<char>::empty());
    reveal_strlit("photo.bin");
    reveal_strlit("bin");
    assert("photo.bin"@ =~= ("photo"@ + seq!['.']) + "bin"@);
    lemma_plain_value(Sniffed { stem, mime: None }, "photo"@, 5);
}

/// AT-36: `x.pdf.` sniffed as no type.
proof fn lemma_value_x_pdf_dot_as_unknown(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: None }, "x.pdf."@) == "x.pdf..bin"@,
{
    // `x.pdf.`
    reveal_strlit("x.pdf.");
    reveal_strlit("x.pdf");
    lemma_ext("x.pdf"@, Seq::<char>::empty());
    assert("x.pdf."@ =~= ("x.pdf"@ + seq!['.']) + Seq::<char>::empty());
    assert(spec_folded(Seq::<char>::empty()) =~= Seq::<char>::empty());
    lemma_listed_chars(None, Seq::<char>::empty());
    reveal_strlit("x.pdf..bin");
    reveal_strlit("bin");
    assert("x.pdf..bin"@ =~= ("x.pdf."@ + seq!['.']) + "bin"@);
    lemma_plain_value(Sniffed { stem, mime: None }, "x.pdf."@, 1);
}

/// AT-36: `x.pdf ` sniffed as no type.
proof fn lemma_value_x_pdf_space_as_unknown(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: None }, "x.pdf "@) == "x.pdf .bin"@,
{
    // `x.pdf `
    reveal_strlit("x.pdf ");
    reveal_strlit("x");
    reveal_strlit("pdf ");
    lemma_ext("x"@, "pdf "@);
    assert("x.pdf "@ =~= ("x"@ + seq!['.']) + "pdf "@);
    assert(spec_folded("pdf "@) =~= "pdf "@);
    reveal_strlit("x.pdf .bin");
    reveal_strlit("bin");
    assert("x.pdf .bin"@ =~= ("x.pdf "@ + seq!['.']) + "bin"@);
    lemma_plain_value(Sniffed { stem, mime: None }, "x.pdf "@, 1);
}

/// AT-36: `x.lnk` sniffed as no type.
proof fn lemma_value_x_lnk_as_unknown(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: None }, "x.lnk"@) == "x.lnk.bin"@,
{
    // `x.lnk`
    reveal_strlit("x.lnk");
    reveal_strlit("x");
    reveal_strlit("lnk");
    lemma_ext("x"@, "lnk"@);
    assert("x.lnk"@ =~= ("x"@ + seq!['.']) + "lnk"@);
    assert(spec_folded("lnk"@) =~= "lnk"@);
    reveal_strlit("x.lnk.bin");
    reveal_strlit("bin");
    assert("x.lnk.bin"@ =~= ("x.lnk"@ + seq!['.']) + "bin"@);
    lemma_plain_value(Sniffed { stem, mime: None }, "x.lnk"@, 1);
}

/// AT-36: `/.tmux.conf`, whose separator is replaced first.
proof fn lemma_value_separator(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "/.tmux.conf"@)
            == "_.tmux.conf"@,
{
    // `_.tmux.conf`
    reveal_strlit("_.tmux.conf");
    reveal_strlit("_.tmux");
    reveal_strlit("conf");
    lemma_ext("_.tmux"@, "conf"@);
    assert("_.tmux.conf"@ =~= ("_.tmux"@ + seq!['.']) + "conf"@);
    assert(spec_folded("conf"@) =~= "conf"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Text) }, "_.tmux.conf"@, 1);
    reveal_strlit("/.tmux.conf");
    lemma_cleaned_as("/.tmux.conf"@, "_.tmux.conf"@);
    lemma_cleaned("_.tmux.conf"@);
}

/// AT-36: `what?.png`, whose question mark is replaced first.
proof fn lemma_value_question(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Png) }, "what?.png"@) == "what_.png"@,
{
    // `what_.png`
    reveal_strlit("what_.png");
    reveal_strlit("what_");
    reveal_strlit("png");
    lemma_ext("what_"@, "png"@);
    assert("what_.png"@ =~= ("what_"@ + seq!['.']) + "png"@);
    assert(spec_folded("png"@) =~= "png"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Png) }, "what_.png"@, 5);
    reveal_strlit("what?.png");
    lemma_cleaned_as("what?.png"@, "what_.png"@);
    lemma_cleaned("what_.png"@);
}

/// AT-36: `NUL.txt`, a device name.
proof fn lemma_value_device(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "NUL.txt"@) == "_NUL.txt"@,
{
    let name = "NUL.txt"@;
    reveal_strlit("NUL.txt");
    reveal_strlit("_NUL.txt");
    reveal_strlit("_NUL");
    reveal_strlit("txt");
    lemma_cleaned(name);
    assert(vstd::utf8::is_ascii_chars(name));
    vstd::utf8::is_ascii_chars_encode_utf8(name);
    assert(vstd::utf8::encode_utf8(name)[0] == name[0] as u8);
    lemma_trimmed_has(vstd::utf8::encode_utf8(name), 0);
    lemma_base(name, 3, 3);
    assert("_NUL.txt"@ =~= seq!['_'] + name);
    lemma_ext("_NUL"@, "txt"@);
    assert("_NUL.txt"@ =~= ("_NUL"@ + seq!['.']) + "txt"@);
    assert(spec_folded("txt"@) =~= "txt"@);
}

/// AT-36: a name of dots and spaces, which is blank.
proof fn lemma_value_blank(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: None }, " . "@) == "file.bin"@,
{
    let name = " . "@;
    reveal_strlit(" . ");
    let rest = seq!['.', ' '];
    assert(name =~= seq![' '] + rest);
    lemma_at40_no_space_at_the_beginning(rest, ' ', 0);
    lemma_cleaned(rest);
    assert(vstd::utf8::is_ascii_chars(rest));
    vstd::utf8::is_ascii_chars_encode_utf8(rest);
    assert(vstd::utf8::encode_utf8(rest) =~= seq![0x2eu8, 0x20u8]);
    reveal_with_fuel(spec_trimmed, 4);
}

/// AT-40: the values of the cleaning alone.
proof fn lemma_at40_cleaned_in_values()
    ensures
        spec_cleaned(seq!['\u{202e}', ' ', '.', 'a']) == seq!['.', 'a'],
        spec_cleaned(seq![' ', '\u{2066}', ' ', '.', 'a']) == seq!['.', 'a'],
        spec_cleaned(seq!['/', ' ', '.', 'a']) == seq!['_', ' ', '.', 'a'],
        spec_cleaned(seq!['.', ' ', 'a']) == seq!['.', ' ', 'a'],
        spec_cleaned(seq!['\t', ' ', 'a']) == seq!['_', ' ', 'a'],
        spec_cleaned(seq!['\u{a0}', '.', 'a']) == seq!['\u{a0}', '.', 'a'],
        spec_cleaned(seq!['\u{3000}', '.', 'a']) == seq!['\u{3000}', '.', 'a'],
        spec_cleaned(seq!['\u{200b}', ' ', '.', 'a']) == seq!['\u{200b}', ' ', '.', 'a'],
{
    reveal_with_fuel(spec_cleaned, 6);
}

/// AT-41: the values of the cleaning alone.
proof fn lemma_at41_cleaned_in_values()
    ensures
        spec_cleaned(seq!['%', ' ', '.', 'a']) == seq!['_', ' ', '.', 'a'],
        spec_cleaned(seq![' ', '%', '%', 'a']) == seq!['_', '_', 'a'],
        spec_cleaned(seq!['\u{66a}', '\u{fe6a}', '\u{ff05}']) == seq![
            '\u{66a}',
            '\u{fe6a}',
            '\u{ff05}',
        ],
{
    reveal_with_fuel(spec_cleaned, 5);
}

/// AT-40: a name behind one space is saved as the name is.
proof fn lemma_value_behind_a_space(sniffed: Sniffed, spaced: Seq<char>, name: Seq<char>)
    requires
        spaced =~= seq![' '] + name,
    ensures
        spec_saved_name(sniffed, spaced) == spec_saved_name(sniffed, name),
{
    lemma_at40_a_space_before_a_name_changes_nothing(sniffed, name, ' ');
}

/// AT-40: `.e.txt` behind three spaces, sniffed as Text.
proof fn lemma_value_three_spaces(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "   .e.txt"@) == ".e.txt.txt"@,
{
    hide(spec_saved_name);
    let sniffed = Sniffed { stem, mime: Some(MimeKey::Text) };
    reveal_strlit(".e.txt");
    reveal_strlit(".e");
    reveal_strlit("txt");
    lemma_ext(".e"@, "txt"@);
    assert(".e.txt"@ =~= (".e"@ + seq!['.']) + "txt"@);
    assert(spec_folded("txt"@) =~= "txt"@);
    reveal_strlit(".e.txt.txt");
    assert(".e.txt.txt"@ =~= (".e.txt"@ + seq!['.']) + "txt"@);
    lemma_plain_value(sniffed, ".e.txt"@, 0);
    reveal_strlit("   .e.txt");
    lemma_value_behind_a_space(sniffed, seq![' '] + ".e.txt"@, ".e.txt"@);
    lemma_value_behind_a_space(sniffed, seq![' '] + (seq![' '] + ".e.txt"@), seq![' '] + ".e.txt"@);
    lemma_value_behind_a_space(sniffed, "   .e.txt"@, seq![' '] + (seq![' '] + ".e.txt"@));
}

/// AT-40: `photo.jpg` sniffed as Jpeg.
proof fn lemma_value_photo_small_jpg_as_jpeg(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Jpeg) }, "photo.jpg"@) == "photo.jpg"@,
{
    reveal_strlit("photo.jpg");
    reveal_strlit("photo");
    reveal_strlit("jpg");
    lemma_ext("photo"@, "jpg"@);
    assert("photo.jpg"@ =~= ("photo"@ + seq!['.']) + "jpg"@);
    assert(spec_folded("jpg"@) =~= "jpg"@);
    lemma_plain_value(Sniffed { stem, mime: Some(MimeKey::Jpeg) }, "photo.jpg"@, 5);
}

/// AT-40: `my photo.jpg`, whose space stays.
proof fn lemma_value_my_photo_as_jpeg(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Jpeg) }, "my photo.jpg"@)
            == "my photo.jpg"@,
{
    let name = "my photo.jpg"@;
    reveal_strlit("my photo.jpg");
    reveal_strlit("my photo");
    reveal_strlit("jpg");
    lemma_ext("my photo"@, "jpg"@);
    assert(name =~= ("my photo"@ + seq!['.']) + "jpg"@);
    assert(spec_folded("jpg"@) =~= "jpg"@);
    lemma_cleaned(name);
    assert(vstd::utf8::is_ascii_chars(name));
    vstd::utf8::is_ascii_chars_encode_utf8(name);
    assert(vstd::utf8::encode_utf8(name)[0] == name[0] as u8);
    lemma_trimmed_has(vstd::utf8::encode_utf8(name), 0);
    lemma_base(name, 8, 8);
}

/// AT-40: a name of spaces alone, which is blank.
proof fn lemma_value_spaces(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: None }, "   "@) == "file.bin"@,
{
    reveal_strlit("   ");
    lemma_cleaned_blank("   "@);
    assert(spec_cleaned("   "@) =~= Seq::<char>::empty());
    assert(vstd::utf8::encode_utf8(Seq::<char>::empty()) =~= Seq::<u8>::empty());
}

/// AT-41: a name is saved as its cleaned form is, given character by
/// character.
proof fn lemma_value_cleaned(sniffed: Sniffed, name: Seq<char>, cleaned: Seq<char>)
    requires
        name.len() == cleaned.len(),
        name.len() > 0 ==> name[0] != ' ' && cleaned[0] != ' ',
        forall|k: int|
            #![trigger name[k]]
            0 <= k < name.len() ==> !spec_bidi(name[k]) && cleaned[k] == if spec_replaced(name[k]) {
                '_'
            } else {
                name[k]
            },
    ensures
        spec_saved_name(sniffed, name) == spec_saved_name(sniffed, cleaned),
{
    lemma_cleaned_as(name, cleaned);
    assert forall|k: int| 0 <= k < cleaned.len() implies spec_plain(#[trigger] cleaned[k]) by {
        assert(cleaned[k] == name[k] || cleaned[k] == '_');
    }
    lemma_cleaned(cleaned);
}

/// AT-41: `%APPDATA%.txt` sniffed as Text.
proof fn lemma_value_appdata(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "%APPDATA%.txt"@)
            == "_APPDATA_.txt"@,
{
    hide(spec_saved_name);
    let sniffed = Sniffed { stem, mime: Some(MimeKey::Text) };
    reveal_strlit("_APPDATA_.txt");
    reveal_strlit("_APPDATA_");
    reveal_strlit("txt");
    lemma_ext("_APPDATA_"@, "txt"@);
    assert("_APPDATA_.txt"@ =~= ("_APPDATA_"@ + seq!['.']) + "txt"@);
    assert(spec_folded("txt"@) =~= "txt"@);
    lemma_plain_value(sniffed, "_APPDATA_.txt"@, 9);
    reveal_strlit("%APPDATA%.txt");
    lemma_value_cleaned(sniffed, "%APPDATA%.txt"@, "_APPDATA_.txt"@);
}

/// AT-41: `%OS%.txt` sniffed as Text.
proof fn lemma_value_os(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "%OS%.txt"@) == "_OS_.txt"@,
{
    hide(spec_saved_name);
    let sniffed = Sniffed { stem, mime: Some(MimeKey::Text) };
    reveal_strlit("_OS_.txt");
    reveal_strlit("_OS_");
    reveal_strlit("txt");
    lemma_ext("_OS_"@, "txt"@);
    assert("_OS_.txt"@ =~= ("_OS_"@ + seq!['.']) + "txt"@);
    assert(spec_folded("txt"@) =~= "txt"@);
    lemma_plain_value(sniffed, "_OS_.txt"@, 4);
    reveal_strlit("%OS%.txt");
    lemma_value_cleaned(sniffed, "%OS%.txt"@, "_OS_.txt"@);
}

/// AT-41: `a%OS%b.txt` sniffed as Text.
proof fn lemma_value_a_os_b(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "a%OS%b.txt"@)
            == "a_OS_b.txt"@,
{
    hide(spec_saved_name);
    let sniffed = Sniffed { stem, mime: Some(MimeKey::Text) };
    reveal_strlit("a_OS_b.txt");
    reveal_strlit("a_OS_b");
    reveal_strlit("txt");
    lemma_ext("a_OS_b"@, "txt"@);
    assert("a_OS_b.txt"@ =~= ("a_OS_b"@ + seq!['.']) + "txt"@);
    assert(spec_folded("txt"@) =~= "txt"@);
    lemma_plain_value(sniffed, "a_OS_b.txt"@, 6);
    reveal_strlit("a%OS%b.txt");
    lemma_value_cleaned(sniffed, "a%OS%b.txt"@, "a_OS_b.txt"@);
}

/// AT-41: `%HOMEDRIVE%.yarnrc.yml` sniffed as Text.
proof fn lemma_value_homedrive(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "%HOMEDRIVE%.yarnrc.yml"@)
            == "_HOMEDRIVE_.yarnrc.yml"@,
{
    hide(spec_saved_name);
    let sniffed = Sniffed { stem, mime: Some(MimeKey::Text) };
    reveal_strlit("_HOMEDRIVE_.yarnrc.yml");
    reveal_strlit("_HOMEDRIVE_.yarnrc");
    reveal_strlit("yml");
    lemma_ext("_HOMEDRIVE_.yarnrc"@, "yml"@);
    assert("_HOMEDRIVE_.yarnrc.yml"@ =~= ("_HOMEDRIVE_.yarnrc"@ + seq!['.']) + "yml"@);
    assert(spec_folded("yml"@) =~= "yml"@);
    lemma_plain_value(sniffed, "_HOMEDRIVE_.yarnrc.yml"@, 11);
    reveal_strlit("%HOMEDRIVE%.yarnrc.yml");
    lemma_value_cleaned(sniffed, "%HOMEDRIVE%.yarnrc.yml"@, "_HOMEDRIVE_.yarnrc.yml"@);
}

/// AT-41: `100%.txt` sniffed as Text.
proof fn lemma_value_hundred(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "100%.txt"@) == "100_.txt"@,
{
    hide(spec_saved_name);
    let sniffed = Sniffed { stem, mime: Some(MimeKey::Text) };
    reveal_strlit("100_.txt");
    reveal_strlit("100_");
    reveal_strlit("txt");
    lemma_ext("100_"@, "txt"@);
    assert("100_.txt"@ =~= ("100_"@ + seq!['.']) + "txt"@);
    assert(spec_folded("txt"@) =~= "txt"@);
    lemma_plain_value(sniffed, "100_.txt"@, 4);
    reveal_strlit("100%.txt");
    lemma_value_cleaned(sniffed, "100%.txt"@, "100_.txt"@);
}

/// AT-41: `%NOSUCH%.txt` sniffed as Text.
proof fn lemma_value_nosuch(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "%NOSUCH%.txt"@)
            == "_NOSUCH_.txt"@,
{
    hide(spec_saved_name);
    let sniffed = Sniffed { stem, mime: Some(MimeKey::Text) };
    reveal_strlit("_NOSUCH_.txt");
    reveal_strlit("_NOSUCH_");
    reveal_strlit("txt");
    lemma_ext("_NOSUCH_"@, "txt"@);
    assert("_NOSUCH_.txt"@ =~= ("_NOSUCH_"@ + seq!['.']) + "txt"@);
    assert(spec_folded("txt"@) =~= "txt"@);
    lemma_plain_value(sniffed, "_NOSUCH_.txt"@, 8);
    reveal_strlit("%NOSUCH%.txt");
    lemma_value_cleaned(sniffed, "%NOSUCH%.txt"@, "_NOSUCH_.txt"@);
}

/// AT-41: `%5cx.txt` sniffed as Text.
proof fn lemma_value_escape(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "%5cx.txt"@) == "_5cx.txt"@,
{
    hide(spec_saved_name);
    let sniffed = Sniffed { stem, mime: Some(MimeKey::Text) };
    reveal_strlit("_5cx.txt");
    reveal_strlit("_5cx");
    reveal_strlit("txt");
    lemma_ext("_5cx"@, "txt"@);
    assert("_5cx.txt"@ =~= ("_5cx"@ + seq!['.']) + "txt"@);
    assert(spec_folded("txt"@) =~= "txt"@);
    lemma_plain_value(sniffed, "_5cx.txt"@, 4);
    reveal_strlit("%5cx.txt");
    lemma_value_cleaned(sniffed, "%5cx.txt"@, "_5cx.txt"@);
}

/// AT-41: `~.txt` sniffed as Text.
proof fn lemma_value_tilde(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "~.txt"@) == "~.txt"@,
{
    hide(spec_saved_name);
    let sniffed = Sniffed { stem, mime: Some(MimeKey::Text) };
    reveal_strlit("~.txt");
    reveal_strlit("~");
    reveal_strlit("txt");
    lemma_ext("~"@, "txt"@);
    assert("~.txt"@ =~= ("~"@ + seq!['.']) + "txt"@);
    assert(spec_folded("txt"@) =~= "txt"@);
    lemma_plain_value(sniffed, "~.txt"@, 1);
}

/// AT-41: `$env.txt` sniffed as Text.
proof fn lemma_value_dollar(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "$env.txt"@) == "$env.txt"@,
{
    hide(spec_saved_name);
    let sniffed = Sniffed { stem, mime: Some(MimeKey::Text) };
    reveal_strlit("$env.txt");
    reveal_strlit("$env");
    reveal_strlit("txt");
    lemma_ext("$env"@, "txt"@);
    assert("$env.txt"@ =~= ("$env"@ + seq!['.']) + "txt"@);
    assert(spec_folded("txt"@) =~= "txt"@);
    lemma_plain_value(sniffed, "$env.txt"@, 4);
}

/// AT-41: `a;b,c.txt` sniffed as Text.
proof fn lemma_value_semicolon(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "a;b,c.txt"@) == "a;b,c.txt"@,
{
    hide(spec_saved_name);
    let sniffed = Sniffed { stem, mime: Some(MimeKey::Text) };
    reveal_strlit("a;b,c.txt");
    reveal_strlit("a;b,c");
    reveal_strlit("txt");
    lemma_ext("a;b,c"@, "txt"@);
    assert("a;b,c.txt"@ =~= ("a;b,c"@ + seq!['.']) + "txt"@);
    assert(spec_folded("txt"@) =~= "txt"@);
    lemma_plain_value(sniffed, "a;b,c.txt"@, 5);
}

/// AT-41: `a...b.txt` sniffed as Text.
proof fn lemma_value_full_stops(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "a...b.txt"@) == "a...b.txt"@,
{
    hide(spec_saved_name);
    let sniffed = Sniffed { stem, mime: Some(MimeKey::Text) };
    reveal_strlit("a...b.txt");
    reveal_strlit("a...b");
    reveal_strlit("txt");
    lemma_ext("a...b"@, "txt"@);
    assert("a...b.txt"@ =~= ("a...b"@ + seq!['.']) + "txt"@);
    assert(spec_folded("txt"@) =~= "txt"@);
    lemma_plain_value(sniffed, "a...b.txt"@, 1);
}

/// AT-41: `%.tmux.conf` sniffed as Text.
proof fn lemma_value_percent_dotfile(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "%.tmux.conf"@)
            == "_.tmux.conf"@,
{
    hide(spec_saved_name);
    let sniffed = Sniffed { stem, mime: Some(MimeKey::Text) };
    reveal_strlit("_.tmux.conf");
    reveal_strlit("_.tmux");
    reveal_strlit("conf");
    lemma_ext("_.tmux"@, "conf"@);
    assert("_.tmux.conf"@ =~= ("_.tmux"@ + seq!['.']) + "conf"@);
    assert(spec_folded("conf"@) =~= "conf"@);
    lemma_plain_value(sniffed, "_.tmux.conf"@, 1);
    reveal_strlit("%.tmux.conf");
    lemma_value_cleaned(sniffed, "%.tmux.conf"@, "_.tmux.conf"@);
}

/// AT-41: `photo.%jpg` sniffed as Jpeg.
proof fn lemma_value_percent_extension(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Jpeg) }, "photo.%jpg"@)
            == "photo._jpg.jpg"@,
{
    hide(spec_saved_name);
    let sniffed = Sniffed { stem, mime: Some(MimeKey::Jpeg) };
    reveal_strlit("photo._jpg");
    reveal_strlit("photo");
    reveal_strlit("_jpg");
    lemma_ext("photo"@, "_jpg"@);
    assert("photo._jpg"@ =~= ("photo"@ + seq!['.']) + "_jpg"@);
    assert(spec_folded("_jpg"@) =~= "_jpg"@);
    lemma_listed_chars(Some(MimeKey::Jpeg), "_jpg"@);
    assert(!small_or_digit("_jpg"@[0]));
    reveal_strlit("jpg");
    reveal_strlit("photo._jpg.jpg");
    assert("photo._jpg.jpg"@ =~= ("photo._jpg"@ + seq!['.']) + "jpg"@);
    lemma_plain_value(sniffed, "photo._jpg"@, 5);
    reveal_strlit("photo.%jpg");
    lemma_value_cleaned(sniffed, "photo.%jpg"@, "photo._jpg"@);
}

/// AT-41: `NUL%.txt` sniffed as Text.
proof fn lemma_value_percent_device(stem: super::Stem)
    ensures
        spec_saved_name(Sniffed { stem, mime: Some(MimeKey::Text) }, "NUL%.txt"@) == "NUL_.txt"@,
{
    hide(spec_saved_name);
    let sniffed = Sniffed { stem, mime: Some(MimeKey::Text) };
    reveal_strlit("NUL_.txt");
    reveal_strlit("NUL_");
    reveal_strlit("txt");
    lemma_ext("NUL_"@, "txt"@);
    assert("NUL_.txt"@ =~= ("NUL_"@ + seq!['.']) + "txt"@);
    assert(spec_folded("txt"@) =~= "txt"@);
    lemma_plain_value(sniffed, "NUL_.txt"@, 4);
    reveal_strlit("NUL%.txt");
    lemma_value_cleaned(sniffed, "NUL%.txt"@, "NUL_.txt"@);
}

/// The cleaned form of a name in which every character stays or is replaced,
/// and the first is no space.
proof fn lemma_cleaned_as(name: Seq<char>, cleaned: Seq<char>)
    requires
        name.len() == cleaned.len(),
        name.len() > 0 ==> name[0] != ' ',
        forall|k: int|
            #![trigger name[k]]
            0 <= k < name.len() ==> !spec_bidi(name[k]) && cleaned[k] == if spec_replaced(name[k]) {
                '_'
            } else {
                name[k]
            },
    ensures
        spec_cleaned(name) == cleaned,
    decreases name.len(),
{
    if name.len() > 0 {
        lemma_cleaned_as(name.drop_last(), cleaned.drop_last());
        assert(cleaned =~= cleaned.drop_last().push(cleaned.last()));
    } else {
        assert(cleaned =~= name);
    }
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

/// What stands before the extension of a neutral name.
spec fn spec_neutral_stem(sniffed: Sniffed) -> Seq<char> {
    match sniffed.mime {
        Some(_) => super::spec_stem(sniffed.stem),
        None => super::spec_stem(super::Stem::File),
    }
}

/// A neutral name is its stem, a full stop and the type's own extension; the
/// stem is not empty and begins with no full stop, and the name is no device
/// name.
proof fn lemma_neutral_parts(sniffed: Sniffed)
    ensures
        ({
            let stem = spec_neutral_stem(sniffed);
            let own = spec_own_extension(sniffed.mime);
            &&& spec_neutral(spec_taken_for(sniffed)) == (stem + seq!['.']) + own
            &&& spec_neutral(spec_taken_for(sniffed)) == stem + (seq!['.'] + own)
            &&& stem.len() > 0
            &&& stem[0] != '.'
            &&& !spec_reserved(spec_neutral(spec_taken_for(sniffed)))
        }),
{
    let stem = spec_neutral_stem(sniffed);
    let own = spec_own_extension(sniffed.mime);
    reveal_strlit("image");
    reveal_strlit("video");
    reveal_strlit("audio");
    reveal_strlit("voice-message");
    reveal_strlit("file");
    if sniffed.mime is None {
        reveal_strlit("file.bin");
        reveal_strlit("bin");
        lemma_stem_base(super::Stem::File, own);
    } else {
        lemma_stem_base(sniffed.stem, own);
    }
    assert(spec_neutral(spec_taken_for(sniffed)) =~= (stem + seq!['.']) + own);
    assert(spec_neutral(spec_taken_for(sniffed)) =~= stem + (seq!['.'] + own));
}

/// The neutral name of a sniffed type is clean: its characters stay, it is
/// no device name, it has at most 18 bytes, it is not blank, the shell does
/// not interpret it, and its extension is listed for what was sniffed.
proof fn lemma_neutral(sniffed: Sniffed)
    ensures
        ({
            let neutral = spec_neutral(spec_taken_for(sniffed));
            let bytes = vstd::utf8::encode_utf8(neutral);
            &&& forall|k: int| 0 <= k < neutral.len() ==> spec_plain(#[trigger] neutral[k])
            &&& !spec_reserved(neutral)
            &&& bytes.len() <= 18
            &&& spec_trimmed(bytes).len() > 0
            &&& !spec_shell_interpreted(bytes)
            &&& spec_listed(sniffed.mime, spec_folded(spec_name_extension(neutral)))
        }),
{
    let neutral = spec_neutral(spec_taken_for(sniffed));
    let own = spec_own_extension(sniffed.mime);
    let stem = spec_neutral_stem(sniffed);
    super::lemma_at1_names_are_few_and_plain(spec_taken_for(sniffed));
    assert(vstd::utf8::is_ascii_chars(neutral));
    vstd::utf8::is_ascii_chars_encode_utf8(neutral);
    lemma_neutral_parts(sniffed);
    lemma_own_extension(sniffed.mime);
    lemma_listed_ending(sniffed.mime, stem, own);
    lemma_ext(stem, own);
}

/// The characters of a cut name are characters of the name: when every
/// character of the name stays, every one of the cut name does.
#[verifier::spinoff_prover]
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
