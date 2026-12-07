// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The saved-file name: what the save dialog offers for a file someone sent.
//!
//! Component 17 of [verification.md](../../../../docs/verification.md),
//! properties AT-18 and AT-19. The sender chooses an inbound file's name and
//! extension, so "Save as" never takes them as given
//! ([privacy-and-security.md](../../../../docs/privacy-and-security.md#saved-files)).
//! The operating system decides by a name's extension what a file is, and
//! for some extensions it reads the file as soon as a folder shows it: a
//! shortcut whose icon lives on another machine makes Windows contact that
//! machine and offer the user's credentials. [`saved_name`] gives the name
//! the dialog pre-fills, from the type sniffed from the file's bytes and
//! the name the sender offered: its extension is the sniffed type's own
//! where the type is on the allow-list of [`super::MimeKey`], and it never
//! ends in an extension the shell interprets.
//!
//! Names are compared as their UTF-8 bytes, ASCII case-insensitively, as
//! the file systems kyubi runs on compare extensions.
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

/// AT-19. Whether a name is one the shell interprets: without the dots and
/// spaces it ends in, it ends, in any ASCII case, in `.lnk`, `.url`,
/// `.library-ms`, `.searchconnector-ms`, `.scf` or `.desktop`.
pub closed spec fn spec_shell_interpreted(name: Seq<u8>) -> bool {
    let trimmed = spec_trimmed(name);
    ends_folded(trimmed, dot_lnk()) || ends_folded(trimmed, dot_url()) || ends_folded(
        trimmed,
        dot_library_ms(),
    ) || ends_folded(trimmed, dot_searchconnector_ms()) || ends_folded(trimmed, dot_scf())
        || ends_folded(trimmed, dot_desktop())
}

/// AT-18. A full stop and the extension of a type on the allow-list, as
/// UTF-8 bytes.
pub closed spec fn spec_dot_extension(mime: MimeKey) -> Seq<u8> {
    vstd::utf8::encode_utf8(seq!['.'] + spec_extension(mime))
}

/// AT-18, AT-19. The name the save dialog pre-fills. An offered name that
/// is empty once its trailing dots and spaces are gone gives the neutral
/// name of the sniffed type (AT-1). For a type on the allow-list the name
/// is the offered one when that already ends in the type's extension, and
/// the offered one with a full stop and the extension appended otherwise.
/// For any other type it is the offered name, with `.bin` appended when the
/// shell would interpret it.
pub closed spec fn spec_saved_name(sniffed: Sniffed, offered: Seq<char>) -> Seq<char> {
    let bytes = vstd::utf8::encode_utf8(offered);
    if spec_trimmed(bytes).len() == 0 {
        spec_neutral(sniffed)
    } else {
        match sniffed.mime {
            Some(mime) => if ends_folded(bytes, spec_dot_extension(mime)) {
                offered
            } else {
                (offered + seq!['.']) + spec_extension(mime)
            },
            None => if spec_shell_interpreted(bytes) {
                offered + ".bin"@
            } else {
                offered
            },
        }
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
    )
}

/// Gives the name the save dialog pre-fills for an inbound file, from the
/// type sniffed from its bytes and the name its sender offered.
///
/// - AT-18: for a type on the allow-list the name ends in the type's own
///   extension: the offered name when it already does, in any ASCII case,
///   and the offered name with the extension appended otherwise. An offered
///   name with nothing but dots and spaces gives the neutral name of the
///   type. Nothing is taken away from the offered name.
/// - AT-19: the name is never one the shell interprets. For a type without
///   an entry, an offered name that ends in `.lnk`, `.url`, `.library-ms`,
///   `.searchconnector-ms`, `.scf` or `.desktop`, in any ASCII case and
///   whatever dots and spaces follow, gets `.bin` appended; any other is
///   offered as it is.
/// - AT-8: no precondition, no panic.
pub fn saved_name(sniffed: Sniffed, offered: &str) -> (name: String)
    ensures
        name@ == spec_saved_name(sniffed, offered@),
        !spec_shell_interpreted(vstd::utf8::encode_utf8(name@)),
        name@.len() > 0,
{
    proof {
        lemma_at19_never_a_name_the_shell_interprets(sniffed, offered@);
    }
    let bytes = utf8(offered);
    if trimmed_len(bytes) == 0 {
        return neutral_name(sniffed);
    }
    match sniffed.mime {
        Some(mime) => {
            let mut dotted = ".".to_owned();
            dotted.push_str(extension(mime));
            let suffix = utf8(dotted.as_str());
            proof {
                reveal_strlit(".");
                assert(bytes@.subrange(0, bytes@.len() as int) =~= bytes@);
                assert(dotted@ =~= seq!['.'] + spec_extension(mime));
            }
            if ends_with_folded(bytes, bytes.len(), suffix) {
                offered.to_owned()
            } else {
                let mut name = offered.to_owned();
                name.push('.');
                name.push_str(extension(mime));
                name
            }
        },
        None => if shell_interpreted(bytes) {
            let mut name = offered.to_owned();
            name.push_str(".bin");
            name
        } else {
            offered.to_owned()
        },
    }
}

/// AT-18. The saved name keeps the offered one and ends in the sniffed
/// type's extension. For a type on the allow-list and an offered name that
/// is not blank, the name is the offered name or the offered name with a
/// full stop and the extension, and either way its bytes end in the
/// extension. A blank offered name gives the neutral name.
pub proof fn lemma_at18_the_extension_is_the_sniffed_types(sniffed: Sniffed, offered: Seq<char>)
    ensures
        spec_trimmed(vstd::utf8::encode_utf8(offered)).len() == 0 ==> spec_saved_name(
            sniffed,
            offered,
        ) == spec_neutral(sniffed),
        spec_trimmed(vstd::utf8::encode_utf8(offered)).len() > 0 ==> offered.is_prefix_of(
            spec_saved_name(sniffed, offered),
        ),
        spec_trimmed(vstd::utf8::encode_utf8(offered)).len() > 0 ==> (sniffed.mime matches Some(
            mime,
        ) ==> ends_folded(
            vstd::utf8::encode_utf8(spec_saved_name(sniffed, offered)),
            spec_dot_extension(mime),
        )),
        spec_trimmed(vstd::utf8::encode_utf8(offered)).len() > 0 && sniffed.mime is None
            ==> spec_saved_name(sniffed, offered) == offered || spec_saved_name(sniffed, offered)
            == offered + ".bin"@,
{
    let bytes = vstd::utf8::encode_utf8(offered);
    let saved = spec_saved_name(sniffed, offered);
    if spec_trimmed(bytes).len() > 0 {
        match sniffed.mime {
            Some(mime) => {
                if !ends_folded(bytes, spec_dot_extension(mime)) {
                    lemma_appended_extension(offered, mime);
                    lemma_ends_in_itself(bytes, spec_dot_extension(mime));
                }
            },
            None => {},
        }
    }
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
        forall|name: Seq<u8>| #[trigger]
            spec_shell_interpreted(name) <==> ends_folded(spec_trimmed(name), dot_lnk())
                || ends_folded(spec_trimmed(name), dot_url()) || ends_folded(
                spec_trimmed(name),
                dot_library_ms(),
            ) || ends_folded(spec_trimmed(name), dot_searchconnector_ms()) || ends_folded(
                spec_trimmed(name),
                dot_scf(),
            ) || ends_folded(spec_trimmed(name), dot_desktop()),
{
    let bytes = vstd::utf8::encode_utf8(offered);
    if spec_trimmed(bytes).len() == 0 {
        lemma_neutral_not_interpreted(sniffed);
    } else {
        match sniffed.mime {
            Some(mime) => {
                lemma_dot_extension_tail(mime);
                if ends_folded(bytes, spec_dot_extension(mime)) {
                    lemma_tail_not_interpreted(bytes, spec_dot_extension(mime));
                } else {
                    lemma_appended_extension(offered, mime);
                    lemma_ends_in_itself(bytes, spec_dot_extension(mime));
                    lemma_tail_not_interpreted(
                        bytes + spec_dot_extension(mime),
                        spec_dot_extension(mime),
                    );
                }
            },
            None => {
                if spec_shell_interpreted(bytes) {
                    let bin = vstd::utf8::encode_utf8(".bin"@);
                    lemma_bin_tail();
                    vstd::utf8::encode_utf8_concat(offered, ".bin"@);
                    lemma_ends_in_itself(bytes, bin);
                    lemma_tail_not_interpreted(bytes + bin, bin);
                }
            },
        }
    }
}

/// Whether a byte is a lowercase ASCII letter or a digit: one that folding
/// leaves as it is, and neither a dot nor a space.
spec fn plain_byte(b: u8) -> bool {
    (0x61 <= b <= 0x7a) || (0x30 <= b <= 0x39)
}

/// Whether a name that ends in `tail` is safe by its last two bytes: both
/// are plain, and together they end none of the six extensions the shell
/// interprets (`nk`, `rl`, `ms`, `cf` and `op`).
spec fn safe_tail(tail: Seq<u8>) -> bool {
    &&& tail.len() >= 2
    &&& plain_byte(tail[tail.len() - 1])
    &&& plain_byte(tail[tail.len() - 2])
    &&& !(tail[tail.len() - 2] == 0x6e && tail[tail.len() - 1] == 0x6b)
    &&& !(tail[tail.len() - 2] == 0x72 && tail[tail.len() - 1] == 0x6c)
    &&& !(tail[tail.len() - 2] == 0x6d && tail[tail.len() - 1] == 0x73)
    &&& !(tail[tail.len() - 2] == 0x63 && tail[tail.len() - 1] == 0x66)
    &&& !(tail[tail.len() - 2] == 0x6f && tail[tail.len() - 1] == 0x70)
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

/// A name that ends, in any ASCII case, in a safe tail is none the shell
/// interprets: it ends in no dot or space, so it is its own trimmed form,
/// and its last two bytes end none of the six extensions.
proof fn lemma_tail_not_interpreted(name: Seq<u8>, tail: Seq<u8>)
    requires
        ends_folded(name, tail),
        safe_tail(tail),
    ensures
        !spec_shell_interpreted(name),
{
    crate::network::lemma_ends_folded(name, tail);
    let sub = name.subrange(name.len() - tail.len(), name.len() as int);
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(sub, tail);
    let last = name[name.len() - 1];
    let before = name[name.len() - 2];
    assert(sub[tail.len() - 1] == last);
    assert(sub[tail.len() - 2] == before);
    lemma_does_not_end_in(name, dot_lnk());
    lemma_does_not_end_in(name, dot_url());
    lemma_does_not_end_in(name, dot_scf());
    lemma_does_not_end_in(name, dot_desktop());
    lemma_does_not_end_in(name, dot_library_ms());
    lemma_does_not_end_in(name, dot_searchconnector_ms());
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

} // verus!
