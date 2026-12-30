// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command language: what the text behind a slash command's name says,
//! what the word at the caret is, and whom a word or a pattern names.
//!
//! Component 114 of [verification.md](../../../docs/verification.md),
//! properties CL-1 to CL-22 but for CL-19, which is retired (D460 to D462,
//! D466).
//! [`split_draft`](crate::composer::split_draft) separates `/name` from the
//! rest (SL-3); this module reads the rest by the command's [`Table`]. The
//! shell asks:
//!
//! - [`read`] when a command is run and, for the line above the composer,
//!   after each change of the draft: what was given, or the first mistake;
//! - [`unquote`] for the bytes a flag's value stands for;
//! - [`place_at`] after each change of the draft or the caret, for what
//!   completes there;
//! - [`behind_space`] before a message is sent, for a command that only
//!   white space keeps from being one;
//! - [`near`] for the name that was probably meant;
//! - [`target`] for what an argument names: a user, a room, a pattern, or
//!   nothing it may guess at;
//! - [`matches_pattern`] and [`names_everybody`] for a pattern of user IDs.
//!
//! Every offset is in UTF-8 bytes of the whole draft, as a
//! [`Mention`]'s are. The words are split by bytes of ASCII alone, and the
//! few characters that a refusal looks for are compared by their bytes, so
//! nothing is decoded, and in a UTF-8 text no span cuts a character (CL-10).
//! `read` and `place_at` run on every key press over drafts of up to 64 KiB:
//! their bodies go through the text once, with one place in the mentions
//! that only moves on. The draft's text is the user's: nothing here is
//! written to a log.
#![expect(
    clippy::manual_range_contains,
    reason = "the comparisons are the spec functions' ranges, written as they write them"
)]
#![expect(
    clippy::byte_char_slices,
    reason = "a byte-string literal has no value in a specification, an array of bytes has"
)]

mod built;
mod caret;
mod cut;
mod hidden;
mod names;
mod pattern;
mod place;
mod reader;
mod same;
mod words;

use vstd::prelude::*;

#[cfg(verus_only)]
pub(crate) use self::{
    built::lemma_escaped,
    words::{
        lemma_close, lemma_covered, lemma_fits, lemma_word_end, lemma_word_end_is,
        lemma_word_start, lemma_word_start_is,
    },
};
#[cfg(verus_only)]
use self::{
    built::*, caret::*, cut::*, hidden::*, names::*, pattern::*, place::*, reader::*, same::*,
    words::*,
};
use crate::composer::{Mention, mentions_ok};
use crate::ids::{RoomAlias, RoomId, UserId};
#[cfg(verus_only)]
use crate::ids::{opaque_ok, room_alias_ok, room_id_ok, user_id_acceptable, user_id_compliant};
use crate::settings::bytes_eq;
use vstd::slice::{slice_subrange, slice_to_vec};
#[cfg(verus_only)]
use vstd::utf8::encode_utf8;

verus! {

/// CL-1. Whether a byte is white space: a space, a tab, a line feed or a
/// carriage return, the four that end a command's name (SL-3).
pub open(crate) spec fn spec_space(byte: u8) -> bool {
    byte == 0x20u8 || byte == 0x09u8 || byte == 0x0au8 || byte == 0x0du8
}

/// CL-3. Whether a byte is a letter of ASCII.
pub closed spec fn spec_letter(byte: u8) -> bool {
    b'a' <= byte <= b'z' || b'A' <= byte <= b'Z'
}

/// CL-3. Whether a byte is a digit of ASCII.
pub closed spec fn spec_digit(byte: u8) -> bool {
    b'0' <= byte <= b'9'
}

/// CL-8 and CL-15. How many bytes the white space at `at` has that parts no
/// words, or 0 where there is none: a vertical tab, a form feed, or, in
/// UTF-8, U+00A0, U+1680, U+2000 to U+200B, U+2028, U+2029, U+202F, U+205F,
/// U+3000 or U+FEFF.
pub open(crate) spec fn spec_wide(text: Seq<u8>, at: int) -> int {
    if !(0 <= at < text.len()) {
        0
    } else if text[at] == 0x0bu8 || text[at] == 0x0cu8 {
        1
    } else if at + 1 < text.len() && text[at] == 0xc2u8 && text[at + 1] == 0xa0u8 {
        2
    } else if at + 2 < text.len() && spec_wide_three(text[at], text[at + 1], text[at + 2]) {
        3
    } else {
        0
    }
}

/// CL-8 and CL-15. Whether three bytes are one of the characters of
/// [`spec_wide`] that have three.
pub open(crate) spec fn spec_wide_three(a: u8, b: u8, c: u8) -> bool {
    ||| a == 0xe1u8 && b == 0x9au8 && c == 0x80u8
    ||| a == 0xe2u8 && b == 0x80u8 && (0x80u8 <= c <= 0x8bu8 || c == 0xa8u8 || c == 0xa9u8 || c
        == 0xafu8)
    ||| a == 0xe2u8 && b == 0x81u8 && c == 0x9fu8
    ||| a == 0xe3u8 && b == 0x80u8 && c == 0x80u8
    ||| a == 0xefu8 && b == 0xbbu8 && c == 0xbfu8
}

/// CL-8. Whether white space that parts no words ends right before `at`.
pub open(crate) spec fn spec_behind_wide(text: Seq<u8>, at: int) -> bool {
    spec_wide(text, at - 1) == 1 || spec_wide(text, at - 2) == 2 || spec_wide(text, at - 3) == 3
}

/// CL-8. Whether a dash stands at `at` that was made longer: U+2010 to U+2015
/// or U+2212, in UTF-8.
pub closed spec fn spec_long_dash(text: Seq<u8>, at: int) -> bool {
    &&& 0 <= at && at + 2 < text.len() && text[at] == 0xe2u8
    &&& text[at + 1] == 0x80u8 && 0x90u8 <= text[at + 2] <= 0x95u8 || text[at + 1] == 0x88u8
        && text[at + 2] == 0x92u8
}

/// CL-1. Whether a mention holds the byte at `at`.
pub open(crate) spec fn spec_covered(mentions: Seq<Mention>, at: int) -> bool
    decreases mentions.len(),
{
    mentions.len() > 0 && (mentions.last().start <= at < mentions.last().end || spec_covered(
        mentions.drop_last(),
        at,
    ))
}

/// CL-1. Whether the byte at `at` parts two words: it is white space, and no
/// mention holds it.
pub open(crate) spec fn spec_break(text: Seq<u8>, mentions: Seq<Mention>, at: int) -> bool {
    0 <= at < text.len() && spec_space(text[at]) && !spec_covered(mentions, at)
}

/// CL-1. Where the next word from `at` on starts, or the text's end.
pub open(crate) spec fn spec_word_start(text: Seq<u8>, mentions: Seq<Mention>, at: int) -> int
    decreases text.len() - at,
{
    if at < text.len() && spec_break(text, mentions, at) {
        spec_word_start(text, mentions, at + 1)
    } else {
        at
    }
}

/// CL-1. Where the word that holds `at` ends: at the first byte from `at` on
/// that parts words, or at the text's end.
pub open(crate) spec fn spec_word_end(text: Seq<u8>, mentions: Seq<Mention>, at: int) -> int
    decreases text.len() - at,
{
    if at < text.len() && !spec_break(text, mentions, at) {
        spec_word_end(text, mentions, at + 1)
    } else {
        at
    }
}

/// CL-2. Where a long flag's name ends: at the first `=` from `at` on that no
/// mention holds or at the word's end, whichever comes first.
pub closed spec fn spec_name_end(text: Seq<u8>, mentions: Seq<Mention>, at: int) -> int
    decreases text.len() - at,
{
    if at < text.len() && !spec_break(text, mentions, at) && (text[at] != b'=' || spec_covered(
        mentions,
        at,
    )) {
        spec_name_end(text, mentions, at + 1)
    } else {
        at
    }
}

/// CL-10. Where the character that starts before `at` ends: behind the bytes
/// from `at` on that carry a character of UTF-8 on.
pub closed spec fn spec_char_end(text: Seq<u8>, at: int) -> int
    decreases text.len() - at,
{
    if at < text.len() && 0x80u8 <= text[at] < 0xc0u8 {
        spec_char_end(text, at + 1)
    } else {
        at
    }
}

/// CL-10. What the bytes from `start` up to `end` hold of the first `upto`
/// mentions.
pub open(crate) spec fn spec_holds(mentions: Seq<Mention>, start: int, end: int, upto: int) -> Holds
    decreases upto,
{
    if upto <= 0 || upto > mentions.len() {
        Holds::Text
    } else if mentions[upto - 1].start == start && mentions[upto - 1].end == end {
        Holds::Mention((upto - 1) as usize)
    } else if mentions[upto - 1].start < end && start < mentions[upto - 1].end {
        Holds::Mixed
    } else {
        spec_holds(mentions, start, end, upto - 1)
    }
}

/// CL-10. The span from `start` up to `end`.
pub open(crate) spec fn spec_span(mentions: Seq<Mention>, start: int, end: int) -> Span {
    Span {
        start: start as usize,
        end: end as usize,
        holds: spec_holds(mentions, start, end, mentions.len() as int),
    }
}

/// CL-3. Whether the word that starts at `at` is a flag, where one may stand:
/// a `-` with a second byte that is neither white space nor a digit, or with a
/// mention right behind it. A mention never is one.
pub closed spec fn spec_flag_word(text: Seq<u8>, mentions: Seq<Mention>, at: int) -> bool {
    &&& 0 <= at && at + 1 < text.len()
    &&& text[at] == b'-' && !spec_covered(mentions, at)
    &&& spec_covered(mentions, at + 1) || !spec_space(text[at + 1]) && !spec_digit(text[at + 1])
}

/// CL-6. Whether the word that starts at `at` is `--`, which ends the flags
/// and the arguments.
pub closed spec fn spec_ends_flags(text: Seq<u8>, mentions: Seq<Mention>, at: int) -> bool {
    &&& spec_flag_word(text, mentions, at)
    &&& text[at + 1] == b'-' && !spec_covered(mentions, at + 1)
    &&& spec_word_end(text, mentions, at) == at + 2
}

/// CL-8. Whether what stands at `at` looks like a flag where none may stand:
/// `--`, a `-` and a letter, or a dash made longer with a letter, a `-` or
/// another such dash right behind it. A mention's first byte never does.
pub closed spec fn spec_looks(text: Seq<u8>, mentions: Seq<Mention>, at: int) -> bool {
    &&& 0 <= at < text.len() && !spec_covered(mentions, at)
    &&& text[at] == b'-' && at + 1 < text.len() && (text[at + 1] == b'-' || spec_letter(
        text[at + 1],
    )) || spec_long_dash(text, at) && at + 3 < text.len() && (text[at + 3] == b'-' || spec_letter(
        text[at + 3],
    ) || spec_long_dash(text, at + 3))
}

/// CL-8. The first place from `at` up to `end`, right behind white space that
/// parts no words, where something looks like a flag.
pub closed spec fn spec_hidden_flag(
    text: Seq<u8>,
    mentions: Seq<Mention>,
    at: int,
    end: int,
) -> Option<int>
    decreases end - at,
{
    if at >= end {
        None
    } else if spec_behind_wide(text, at) && spec_looks(text, mentions, at) {
        Some(at)
    } else {
        spec_hidden_flag(text, mentions, at + 1, end)
    }
}

/// CL-2. Whether a long name can be typed: it is not empty, starts with no
/// `-`, and holds no `=` and no white space that parts words. A flag with any
/// other name is found by its letter alone.
pub open(crate) spec fn spec_typable(long: Seq<u8>) -> bool {
    long.len() > 0 && long[0] != b'-' && spec_typable_from(long, 0)
}

/// CL-2. Whether a long name holds no `=` and no white space from `at` on.
pub open(crate) spec fn spec_typable_from(long: Seq<u8>, at: int) -> bool
    decreases long.len() - at,
{
    at >= long.len() || long[at] != b'=' && !spec_space(long[at]) && spec_typable_from(long, at + 1)
}

/// CL-8. Whether no long name of the table holds white space that parts no
/// words, as [`spec_wide`] lists it. [`spec_typable`] lets such a name be
/// typed, and with a dash behind that white space the name itself looks like
/// a hidden flag.
pub closed spec fn spec_plain_names(table: TableModel) -> bool {
    forall|i: int, at: int|
        0 <= i < table.flags.len() && 1 <= at <= table.flags[i].long.len()
            ==> !#[trigger] spec_behind_wide(table.flags[i].long, at)
}

/// CL-2. Whether `name` begins the flag's long name, or is all of it, where
/// that name can be typed.
pub closed spec fn spec_begins(flag: FlagModel, name: Seq<u8>) -> bool {
    &&& spec_typable(flag.long)
    &&& name.len() <= flag.long.len() && flag.long.subrange(0, name.len() as int) == name
}

/// CL-2. The first flag from `from` on whose long name is `name`, where that
/// can be typed.
pub closed spec fn spec_named(flags: Seq<FlagModel>, name: Seq<u8>, from: int) -> Option<int>
    decreases flags.len() - from,
{
    if from < 0 || from >= flags.len() {
        None
    } else if flags[from].long == name && spec_typable(name) {
        Some(from)
    } else {
        spec_named(flags, name, from + 1)
    }
}

/// CL-2. The first flag from `from` on whose long name begins with `name`.
pub closed spec fn spec_begun(flags: Seq<FlagModel>, name: Seq<u8>, from: int) -> Option<int>
    decreases flags.len() - from,
{
    if from < 0 || from >= flags.len() {
        None
    } else if spec_begins(flags[from], name) {
        Some(from)
    } else {
        spec_begun(flags, name, from + 1)
    }
}

/// CL-2. The flag a long name stands for: the one with that name, or the only
/// one whose name begins so.
pub closed spec fn spec_find_long(flags: Seq<FlagModel>, name: Seq<u8>) -> Found {
    if name.len() == 0 {
        Found::Unknown
    } else {
        match (spec_named(flags, name, 0), spec_begun(flags, name, 0)) {
            (Some(whole), _) => Found::Flag(whole),
            (None, None) => Found::Unknown,
            (None, Some(first)) => if spec_begun(flags, name, first + 1) is Some {
                Found::Ambiguous
            } else {
                Found::Flag(first)
            },
        }
    }
}

/// CL-3. The first flag from `from` on with this short letter. A byte that is
/// no letter of ASCII is none's.
pub closed spec fn spec_find_short(flags: Seq<FlagModel>, letter: u8, from: int) -> Option<int>
    decreases flags.len() - from,
{
    if from < 0 || from >= flags.len() || !spec_letter(letter) {
        None
    } else if flags[from].short == Some(letter) {
        Some(from)
    } else {
        spec_find_short(flags, letter, from + 1)
    }
}

/// CL-5. Whether a quotation starts at `at`: a quotation mark stands there
/// that no mention holds.
pub open(crate) spec fn spec_quoted(text: Seq<u8>, mentions: Seq<Mention>, at: int) -> bool {
    0 <= at < text.len() && (text[at] == b'"' || text[at] == b'\'') && !spec_covered(mentions, at)
}

/// CL-5. Whether the byte at `at` is a backslash that stands before `mark` or
/// before another backslash, and so stands for that byte.
pub open(crate) spec fn spec_escapes(
    text: Seq<u8>,
    mentions: Seq<Mention>,
    mark: u8,
    at: int,
    end: int,
) -> bool {
    &&& 0 <= at && at + 1 < end <= text.len()
    &&& text[at] == b'\\' && !spec_covered(mentions, at)
    &&& (text[at + 1] == mark || text[at + 1] == b'\\') && !spec_covered(mentions, at + 1)
}

/// CL-5. Where a quotation that `mark` began ends: at the first such mark
/// from `at` on that is not escaped and that no mention holds.
pub open(crate) spec fn spec_close(
    text: Seq<u8>,
    mentions: Seq<Mention>,
    mark: u8,
    at: int,
) -> Option<int>
    decreases text.len() - at,
{
    if at < 0 || at >= text.len() {
        None
    } else if text[at] == mark && !spec_covered(mentions, at) {
        Some(at)
    } else if spec_escapes(text, mentions, mark, at, text.len() as int) {
        spec_close(text, mentions, mark, at + 2)
    } else {
        spec_close(text, mentions, mark, at + 1)
    }
}

/// CL-4 and CL-8. What the value that starts at `at` without a quotation comes
/// to: the rest of the word, unless something that looks like a flag stands in
/// it behind white space that parts no words.
pub closed spec fn spec_plain_value(text: Seq<u8>, mentions: Seq<Mention>, at: int) -> ValueEnd {
    let end = spec_word_end(text, mentions, at);
    match spec_hidden_flag(text, mentions, at, end) {
        Some(flag) => ValueEnd::Flag(flag),
        None => ValueEnd::At(end),
    }
}

/// CL-4 and CL-5. What the value that starts at `at` comes to: where it ends,
/// a quotation without an end, something right behind one, or something in it
/// that looks like a flag.
pub closed spec fn spec_value(text: Seq<u8>, mentions: Seq<Mention>, at: int) -> ValueEnd {
    if spec_quoted(text, mentions, at) {
        match spec_close(text, mentions, text[at], at + 1) {
            None => ValueEnd::Unclosed,
            Some(close) => if close + 1 < text.len() && !spec_break(text, mentions, close + 1) {
                ValueEnd::Behind(close + 1)
            } else {
                ValueEnd::At(close + 1)
            },
        }
    } else {
        spec_plain_value(text, mentions, at)
    }
}

/// CL-8. Whether a flag was given already.
pub closed spec fn spec_was_given(given: Seq<Given>, flag: int) -> bool
    decreases given.len(),
{
    given.len() > 0 && (given.last().flag == flag || spec_was_given(given.drop_last(), flag))
}

/// CL-8. Whether giving `flag` now would be once too often.
pub closed spec fn spec_repeats(table: TableModel, reader: Reader, flag: int) -> bool {
    table.flags[flag].takes is One && spec_was_given(reader.flags, flag)
}

/// The reader once a flag without a value was given.
pub closed spec fn spec_with_bare(reader: Reader, flag: int, at: int) -> Reader {
    Reader { at, flags: reader.flags.push(Given { flag: flag as usize, value: None }), ..reader }
}

/// CL-4. What reading `flag`'s value at `at` comes to.
pub closed spec fn spec_with_value(
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    flag: int,
    at: int,
) -> WordStep {
    match spec_value(text, mentions, at) {
        ValueEnd::At(end) => WordStep::Next(
            Reader {
                at: end,
                flags: reader.flags.push(
                    Given { flag: flag as usize, value: Some(spec_span(mentions, at, end)) },
                ),
                ..reader
            },
        ),
        ValueEnd::Unclosed => WordStep::Wrong(
            Mistake {
                kind: MistakeKind::UnclosedQuote { flag: flag as usize },
                span: spec_span(mentions, at, text.len() as int),
            },
        ),
        ValueEnd::Behind(behind) => WordStep::Wrong(
            Mistake {
                kind: MistakeKind::TextBehindQuote { flag: flag as usize },
                span: spec_span(mentions, behind, spec_word_end(text, mentions, behind)),
            },
        ),
        ValueEnd::Flag(hidden) => WordStep::Wrong(
            Mistake {
                kind: MistakeKind::DashValue { flag: flag as usize },
                span: spec_span(mentions, hidden, spec_word_end(text, mentions, hidden)),
            },
        ),
    }
}

/// CL-4 and CL-8. What reading `flag`'s value from the word behind `at` comes
/// to. `written` is the flag as it was typed.
pub closed spec fn spec_with_next_word(
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    flag: int,
    written: Span,
    at: int,
) -> WordStep {
    let word = spec_word_start(text, mentions, at);
    if word >= text.len() {
        WordStep::Wrong(
            Mistake { kind: MistakeKind::MissingValue { flag: flag as usize }, span: written },
        )
    } else if text[word] == b'-' && !spec_covered(mentions, word) || spec_looks(
        text,
        mentions,
        word,
    ) {
        WordStep::Wrong(
            Mistake {
                kind: MistakeKind::DashValue { flag: flag as usize },
                span: spec_span(mentions, word, spec_word_end(text, mentions, word)),
            },
        )
    } else {
        spec_with_value(text, mentions, reader, flag, word)
    }
}

/// CL-2 and CL-4. What the word at `at` that starts with `--` comes to. A name
/// that holds a byte of a mention is no flag's.
pub closed spec fn spec_long_flag(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
) -> WordStep {
    let end = spec_name_end(text, mentions, at + 2);
    let written = spec_span(mentions, at, end);
    let joined = end < text.len() && text[end] == b'=';
    let found = if written.holds is Text {
        spec_find_long(table.flags, text.subrange(at + 2, end))
    } else {
        Found::Unknown
    };
    match found {
        Found::Unknown => WordStep::Wrong(
            Mistake { kind: MistakeKind::UnknownFlag, span: written },
        ),
        Found::Ambiguous => WordStep::Wrong(
            Mistake { kind: MistakeKind::AmbiguousFlag, span: written },
        ),
        Found::Flag(flag) => if table.flags[flag].takes is Nothing {
            if joined {
                WordStep::Wrong(
                    Mistake {
                        kind: MistakeKind::UnwantedValue { flag: flag as usize },
                        span: written,
                    },
                )
            } else {
                WordStep::Next(spec_with_bare(reader, flag, end))
            }
        } else if spec_repeats(table, reader, flag) {
            WordStep::Wrong(
                Mistake { kind: MistakeKind::RepeatedFlag { flag: flag as usize }, span: written },
            )
        } else if joined {
            spec_with_value(text, mentions, reader, flag, end + 1)
        } else {
            spec_with_next_word(text, mentions, reader, flag, written, end)
        },
    }
}

/// CL-3 and CL-4. What the short letters from `at` on come to, up to the
/// word's end or to the first that takes a value. A mention is no letter.
pub closed spec fn spec_short_flags(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
) -> WordStep
    decreases text.len() - at,
{
    if at >= text.len() || spec_break(text, mentions, at) {
        WordStep::Next(Reader { at, ..reader })
    } else if spec_covered(mentions, at) {
        WordStep::Wrong(
            Mistake {
                kind: MistakeKind::UnknownFlag,
                span: spec_span(mentions, at, spec_word_end(text, mentions, at)),
            },
        )
    } else {
        match spec_find_short(table.flags, text[at], 0) {
            None => WordStep::Wrong(
                Mistake {
                    kind: MistakeKind::UnknownFlag,
                    span: spec_span(mentions, at, spec_char_end(text, at + 1)),
                },
            ),
            Some(flag) => if table.flags[flag].takes is Nothing {
                spec_short_flags(
                    table,
                    text,
                    mentions,
                    spec_with_bare(reader, flag, at + 1),
                    at + 1,
                )
            } else if spec_repeats(table, reader, flag) {
                WordStep::Wrong(
                    Mistake {
                        kind: MistakeKind::RepeatedFlag { flag: flag as usize },
                        span: spec_span(mentions, at, at + 1),
                    },
                )
            } else if at + 1 < text.len() && !spec_break(text, mentions, at + 1) {
                spec_with_value(text, mentions, reader, flag, at + 1)
            } else {
                spec_with_next_word(
                    text,
                    mentions,
                    reader,
                    flag,
                    spec_span(mentions, at, at + 1),
                    at + 1,
                )
            },
        }
    }
}

/// CL-6. Whether a word that starts with this byte is one of the command's
/// arguments: `@` for people, `#` or `!` for rooms. For people
/// [`spec_everybody`] is the one other.
pub closed spec fn spec_is_argument(arguments: Arguments, first: u8) -> bool {
    match arguments {
        Arguments::None => false,
        Arguments::People { .. } => first == b'@',
        Arguments::Rooms { .. } => first == b'#' || first == b'!',
    }
}

/// CL-6. Whether the word that starts at `at` stands for everybody (D466): `*`
/// alone, which no mention holds, as the first person of a command that takes
/// people. `count` is how many arguments the command has before it.
pub closed spec fn spec_everybody(
    arguments: Arguments,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    count: int,
    at: int,
) -> bool {
    &&& arguments is People && spec_takes_more(arguments, 0)
    &&& count == 0
    &&& text[at] == b'*' && !spec_covered(mentions, at)
    &&& spec_word_end(text, mentions, at) == at + 1
}

/// CL-6. Whether a command that has `count` arguments takes one more.
pub closed spec fn spec_takes_more(arguments: Arguments, count: int) -> bool {
    match arguments {
        Arguments::None => false,
        Arguments::People { most, .. } | Arguments::Rooms { most, .. } => match most {
            Some(most) => count < most,
            None => true,
        },
    }
}

/// CL-7. Whether a command reads no flags and no arguments at all: it has none,
/// and what follows its name is a message.
pub closed spec fn spec_bare_message(table: TableModel) -> bool {
    table.flags.len() == 0 && table.arguments is None && table.follows is Message
}

/// CL-1 to CL-8. What the word that starts at `at` comes to: the reader goes
/// on behind it, it starts the message or the reason, or it is a mistake.
pub closed spec fn spec_word(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
) -> WordStep {
    let end = spec_word_end(text, mentions, at);
    let word = spec_span(mentions, at, end);
    let open = !reader.ended && !spec_bare_message(table);
    if open && spec_ends_flags(text, mentions, at) {
        WordStep::Next(Reader { at: at + 2, ended: true, ..reader })
    } else if open && spec_flag_word(text, mentions, at) {
        if text[at + 1] == b'-' && !spec_covered(mentions, at + 1) {
            spec_long_flag(table, text, mentions, reader, at)
        } else {
            spec_short_flags(table, text, mentions, reader, at + 1)
        }
    } else if open && (spec_is_argument(table.arguments, text[at]) || spec_everybody(
        table.arguments,
        text,
        mentions,
        reader.args.len() as int,
        at,
    )) {
        if spec_takes_more(table.arguments, reader.args.len() as int) {
            WordStep::Next(Reader { at: end, args: reader.args.push(word), ..reader })
        } else {
            WordStep::Wrong(Mistake { kind: MistakeKind::TooMany, span: word })
        }
    } else if table.follows is Nothing {
        WordStep::Wrong(Mistake { kind: MistakeKind::NoPlace, span: word })
    } else {
        WordStep::Rest
    }
}

/// CL-8. The first place from `at` on that looks like a flag, at the start of
/// a word or behind white space that parts no words. A word that is one
/// quotation, from its first byte to its last, is passed over whole.
pub closed spec fn spec_flag_in(text: Seq<u8>, mentions: Seq<Mention>, at: int) -> Option<int>
    decreases text.len() - at,
{
    let word = spec_word_start(text, mentions, at);
    let reach = match spec_value(text, mentions, word) {
        ValueEnd::At(end) => ValueEnd::At(end),
        _ => spec_plain_value(text, mentions, word),
    };
    if word >= text.len() {
        None
    } else if spec_looks(text, mentions, word) {
        Some(word)
    } else {
        match reach {
            ValueEnd::Flag(flag) => Some(flag),
            ValueEnd::At(end) => if at < end <= text.len() {
                spec_flag_in(text, mentions, end)
            } else {
                None
            },
            _ => None,
        }
    }
}

/// CL-8. The flag that gives the command's reason too, if one does.
pub closed spec fn spec_reason_flag(follows: Follows) -> Option<usize> {
    match follows {
        Follows::Reason { flag, .. } => flag,
        _ => None,
    }
}

/// CL-8 and CL-21. Whether a flag gave the command's reason.
pub closed spec fn spec_reason_given(follows: Follows, given: Seq<Given>) -> bool {
    match spec_reason_flag(follows) {
        Some(flag) => spec_was_given(given, flag as int),
        None => false,
    }
}

/// CL-8. What is wrong with the command's message or reason, which starts at
/// `at`: a flag gave the reason already, or something in it looks like a flag.
/// Nothing is, in a message; and behind `--` nothing in it is looked at.
pub closed spec fn spec_wrong_rest(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
) -> Option<Mistake> {
    if spec_reason_given(table.follows, reader.flags) {
        Some(
            Mistake {
                kind: MistakeKind::ReasonTwice { flag: spec_reason_flag(table.follows)->0 },
                span: spec_span(mentions, at, text.len() as int),
            },
        )
    } else if table.follows is Reason && !reader.ended {
        match spec_flag_in(text, mentions, at) {
            Some(flag) => Some(
                Mistake {
                    kind: MistakeKind::FlagInReason,
                    span: spec_span(mentions, flag, spec_word_end(text, mentions, flag)),
                },
            ),
            None => None,
        }
    } else {
        None
    }
}

/// CL-1 to CL-9. What the text from the reader on comes to: the first mistake,
/// or everything given. A word always moves the reader on
/// ([`lemma_cl1_every_word_moves_on`]), so the last branch is never taken.
pub closed spec fn spec_read_on(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
) -> Result<ReadingModel, Mistake>
    decreases text.len() - reader.at,
{
    let at = spec_word_start(text, mentions, reader.at);
    let done = ReadingModel { flags: reader.flags, args: reader.args, rest: None };
    if at >= text.len() {
        Ok(done)
    } else {
        match spec_word(table, text, mentions, reader, at) {
            WordStep::Wrong(mistake) => Err(mistake),
            WordStep::Rest => match spec_wrong_rest(table, text, mentions, reader, at) {
                Some(mistake) => Err(mistake),
                None => Ok(ReadingModel { rest: Some(at as usize), ..done }),
            },
            WordStep::Next(next) => if reader.at < next.at <= text.len() {
                spec_read_on(table, text, mentions, next)
            } else {
                Ok(done)
            },
        }
    }
}

/// CL-11. Whether the mentions are the mention list of a draft of `len` bytes
/// (SL-6): none is empty or ends past the end, and each ends where the next
/// one starts or before it.
pub open(crate) spec fn spec_fits(len: int, mentions: Seq<Mention>) -> bool {
    &&& forall|i: int|
        0 <= i < mentions.len() ==> (#[trigger] mentions[i]).start < mentions[i].end
            && mentions[i].end <= len
    &&& forall|i: int, j: int|
        0 <= i < j < mentions.len() ==> (#[trigger] mentions[i]).end <= (
        #[trigger] mentions[j]).start
}

/// The reader before the first word.
pub closed spec fn spec_reader(from: int) -> Reader {
    Reader { at: from, flags: Seq::empty(), args: Seq::empty(), ended: false }
}

/// CL-21. What a command was not given that it cannot do without: enough
/// arguments, and then its message or its reason, which a flag may give too.
pub closed spec fn spec_missing(table: TableModel, reading: ReadingModel) -> Option<MistakeKind> {
    let least = match table.arguments {
        Arguments::None => 0usize,
        Arguments::People { least, .. } | Arguments::Rooms { least, .. } => least,
    };
    if reading.args.len() < least {
        Some(MistakeKind::MissingArguments)
    } else if reading.rest is Some {
        None
    } else {
        match table.follows {
            Follows::Nothing => None,
            Follows::Message { needed } => if needed {
                Some(MistakeKind::MissingMessage)
            } else {
                None
            },
            Follows::Reason { needed, .. } => if needed && !spec_reason_given(
                table.follows,
                reading.flags,
            ) {
                Some(MistakeKind::MissingReason)
            } else {
                None
            },
        }
    }
}

/// CL-1 to CL-10 and CL-21. What the text from `from` on says, once `from` and
/// the mentions are the draft's. What is missing counts only where nothing else
/// is wrong.
pub closed spec fn spec_read_whole(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
) -> Result<ReadingModel, Mistake> {
    match spec_read_on(table, text, mentions, spec_reader(from)) {
        Err(mistake) => Err(mistake),
        Ok(reading) => match spec_missing(table, reading) {
            Some(kind) => Err(
                Mistake {
                    kind,
                    span: Span {
                        start: text.len() as usize,
                        end: text.len() as usize,
                        holds: Holds::Text,
                    },
                },
            ),
            None => Ok(reading),
        },
    }
}

/// CL-1 to CL-11 and CL-21. What the text from `from` on says to the command
/// `table` describes.
pub closed spec fn spec_read(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
) -> Result<ReadingModel, Mistake> {
    if !(0 <= from <= text.len()) || !spec_fits(text.len() as int, mentions) {
        Err(
            Mistake {
                kind: MistakeKind::Malformed,
                span: Span { start: 0, end: 0, holds: Holds::Text },
            },
        )
    } else {
        spec_read_whole(table, text, from, mentions)
    }
}

/// CL-12. The bytes from `at` up to `end` of a quotation by `mark`, with each
/// escape resolved.
pub open(crate) spec fn spec_unescaped(
    text: Seq<u8>,
    mentions: Seq<Mention>,
    mark: u8,
    at: int,
    end: int,
) -> Seq<u8>
    decreases end - at,
{
    if at < 0 || at >= end || end > text.len() {
        Seq::empty()
    } else if spec_escapes(text, mentions, mark, at, end) {
        seq![text[at + 1]] + spec_unescaped(text, mentions, mark, at + 2, end)
    } else {
        seq![text[at]] + spec_unescaped(text, mentions, mark, at + 1, end)
    }
}

/// CL-12. The bytes a span stands for: what stands between the marks of a
/// quotation, with its escapes resolved, and of anything else the bytes as
/// they are.
pub open(crate) spec fn spec_unquote(
    text: Seq<u8>,
    mentions: Seq<Mention>,
    start: int,
    end: int,
) -> Seq<u8> {
    if !(0 <= start <= end <= text.len()) {
        Seq::empty()
    } else if spec_fits(text.len() as int, mentions) && spec_quoted(text, mentions, start)
        && spec_close(text, mentions, text[start], start + 1) == Some(end - 1) {
        spec_unescaped(text, mentions, text[start], start + 1, end - 1)
    } else {
        text.subrange(start, end)
    }
}

/// CL-13. The first `upto` flags of the table that may still be offered: each
/// that was not given yet, and each that may be given any number of times, but
/// for a flag that can be typed neither by its name nor by its letter.
pub closed spec fn spec_open(flags: Seq<FlagModel>, given: Seq<Given>, upto: int) -> Seq<usize>
    decreases upto,
{
    if upto <= 0 || upto > flags.len() {
        Seq::empty()
    } else if (flags[upto - 1].takes is Many || !spec_was_given(given, upto - 1))
        && spec_can_be_typed(flags[upto - 1]) {
        spec_open(flags, given, upto - 1).push((upto - 1) as usize)
    } else {
        spec_open(flags, given, upto - 1)
    }
}

/// CL-13. Whether a flag can be typed, by its name or by its letter.
pub closed spec fn spec_can_be_typed(flag: FlagModel) -> bool {
    spec_typable(flag.long) || (flag.short matches Some(letter) && spec_letter(letter))
}

/// CL-13. A place where a flag may stand, with the flags to offer.
pub closed spec fn spec_flag_spot(table: TableModel, reader: Reader, start: int) -> SpotModel {
    SpotModel {
        place: Place::Flag { start: start as usize },
        open: spec_open(table.flags, reader.flags, table.flags.len() as int),
    }
}

/// CL-13. A place that offers no flags.
pub closed spec fn spec_plain_spot(place: Place) -> SpotModel {
    SpotModel { place, open: Seq::empty() }
}

/// CL-13. What the word that starts at `at` and ends at the caret is, where
/// it is no mistake: the reader `before` it became `after`.
pub closed spec fn spec_spot_read(
    table: TableModel,
    before: Reader,
    after: Reader,
    at: int,
) -> SpotModel {
    if after.args.len() > before.args.len() {
        spec_plain_spot(Place::Argument { start: at as usize })
    } else if after.flags.len() > before.flags.len() && after.flags.last().value is Some {
        spec_plain_spot(
            Place::Value {
                flag: after.flags.last().flag,
                start: after.flags.last().value->0.start,
            },
        )
    } else {
        spec_flag_spot(table, before, at)
    }
}

/// CL-13. What the word that starts at `at` is, where `text` ends at the
/// caret and the word is a mistake so far. A quotation still open and a value
/// still to come are a value's; a flag's name that is still being typed, with
/// no mention in it, is a flag; and with any other mistake nothing completes.
pub closed spec fn spec_spot_wrong(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    before: Reader,
    at: int,
    mistake: Mistake,
) -> SpotModel {
    let naming = spec_name_end(text, mentions, at) >= text.len() && spec_span(
        mentions,
        at,
        text.len() as int,
    ).holds is Text;
    match mistake.kind {
        MistakeKind::UnclosedQuote { flag } => spec_plain_spot(
            Place::Value { flag, start: mistake.span.start },
        ),
        MistakeKind::MissingValue { flag } => if naming {
            spec_flag_spot(table, before, at)
        } else {
            spec_plain_spot(Place::Value { flag, start: text.len() as usize })
        },
        MistakeKind::UnknownFlag
        | MistakeKind::AmbiguousFlag
        | MistakeKind::RepeatedFlag { .. } => if naming {
            spec_flag_spot(table, before, at)
        } else {
            spec_plain_spot(Place::Nothing)
        },
        _ => spec_plain_spot(Place::Nothing),
    }
}

/// CL-13. What stands at the end of `text`, which ends at the caret, read
/// from the reader on by the words [`spec_word`] reads. A `-` alone where a
/// flag may stand is a flag about to be typed. Behind `--` no flag and no
/// argument may stand. The last branch is never taken, as in [`spec_read_on`].
pub closed spec fn spec_spot_on(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
) -> SpotModel
    decreases text.len() - reader.at,
{
    let at = spec_word_start(text, mentions, reader.at);
    if at >= text.len() {
        SpotModel {
            place: Place::Between {
                argument: !reader.ended && spec_takes_more(
                    table.arguments,
                    reader.args.len() as int,
                ),
            },
            open: if reader.ended {
                Seq::empty()
            } else {
                spec_open(table.flags, reader.flags, table.flags.len() as int)
            },
        }
    } else if !reader.ended && !spec_bare_message(table) && text[at] == b'-' && !spec_covered(
        mentions,
        at,
    ) && at + 1 == text.len() {
        spec_flag_spot(table, reader, at)
    } else {
        match spec_word(table, text, mentions, reader, at) {
            WordStep::Rest => spec_plain_spot(Place::Rest { start: at as usize }),
            WordStep::Wrong(mistake) => spec_spot_wrong(table, text, mentions, reader, at, mistake),
            WordStep::Next(next) => if next.at >= text.len() {
                spec_spot_read(table, reader, next, at)
            } else if reader.at < next.at {
                spec_spot_on(table, text, mentions, next)
            } else {
                spec_plain_spot(Place::Nothing)
            },
        }
    }
}

/// CL-13. Whether something may complete at the caret: it stands from `from`
/// on in the draft, in no mention, and not at the end of the command's name,
/// where no white space parts it from the name yet.
pub closed spec fn spec_stands(
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    caret: int,
) -> bool {
    &&& 0 <= from <= caret <= text.len()
    &&& spec_fits(text.len() as int, mentions)
    &&& forall|i: int|
        0 <= i < mentions.len() ==> !((#[trigger] mentions[i]).start < caret < mentions[i].end)
    &&& caret == from && from > 0 ==> spec_space(text[from - 1])
}

/// CL-13. What stands at the caret, by the text before it alone.
pub closed spec fn spec_place_at(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    caret: int,
) -> SpotModel {
    if spec_stands(text, from, mentions, caret) {
        spec_spot_on(table, text.take(caret), mentions, spec_reader(from))
    } else {
        spec_plain_spot(Place::Nothing)
    }
}

/// CL-15. How many bytes the white space at `at` has, of any kind, or 0 where
/// there is none.
pub closed spec fn spec_blank(text: Seq<u8>, at: int) -> int {
    if 0 <= at < text.len() && spec_space(text[at]) {
        1
    } else {
        spec_wide(text, at)
    }
}

/// CL-15. Where white space of any kind from `at` on ends.
pub closed spec fn spec_blank_end(text: Seq<u8>, at: int) -> int
    decreases text.len() - at,
{
    if at < text.len() && spec_blank(text, at) > 0 {
        spec_blank_end(text, at + spec_blank(text, at))
    } else {
        at
    }
}

/// CL-15. Where the next white space of any kind from `at` on starts, or the
/// text's end.
pub closed spec fn spec_next_blank(text: Seq<u8>, at: int) -> int
    decreases text.len() - at,
{
    if at < text.len() && spec_blank(text, at) == 0 {
        spec_next_blank(text, at + 1)
    } else {
        at
    }
}

/// CL-15. The name of a command that white space keeps from being one: what
/// stands from behind the first slash up to the next white space, where white
/// space and one slash that no second follows start the draft. White space of
/// any kind counts, at both places.
pub closed spec fn spec_behind_space(text: Seq<u8>) -> Option<Name> {
    let slash = spec_blank_end(text, 0);
    if 0 < slash < text.len() && text[slash] == b'/' && !(slash + 1 < text.len() && text[slash + 1]
        == b'/') {
        Some(Name { start: (slash + 1) as usize, end: spec_next_blank(text, slash + 1) as usize })
    } else {
        None
    }
}

/// CL-16. Whether `b` is `a` with one byte changed.
pub closed spec fn spec_one_changed(a: Seq<u8>, b: Seq<u8>) -> bool {
    a.len() == b.len() && exists|i: int|
        0 <= i < a.len() && a[i] != b[i] && b == a.update(i, #[trigger] b[i])
}

/// CL-16. Whether `b` is `a` with one byte put in.
pub closed spec fn spec_one_added(a: Seq<u8>, b: Seq<u8>) -> bool {
    exists|i: int| 0 <= i < b.len() && a == #[trigger] b.remove(i)
}

/// CL-16. `a` with the bytes at `i` and behind it swapped.
pub closed spec fn spec_swapped(a: Seq<u8>, i: int) -> Seq<u8> {
    a.update(i, a[i + 1]).update(i + 1, a[i])
}

/// CL-16. Whether two names are one slip apart: one byte changed, left out or
/// added, or two unlike neighbours swapped.
pub closed spec fn spec_near(a: Seq<u8>, b: Seq<u8>) -> bool {
    ||| spec_one_changed(a, b)
    ||| spec_one_added(a, b)
    ||| spec_one_added(b, a)
    ||| exists|i: int|
        0 <= i && i + 1 < a.len() && a[i] != a[i + 1] && b == #[trigger] spec_swapped(a, i)
}

/// CL-17. Whether the whole of `id` is what `pattern` describes: `*` stands
/// for any run of bytes, none included, and any other byte for itself.
pub closed spec fn spec_matches(pattern: Seq<u8>, id: Seq<u8>) -> bool
    decreases pattern.len() + id.len(),
{
    if pattern.len() == 0 {
        id.len() == 0
    } else if pattern[0] == b'*' {
        spec_matches(pattern.drop_first(), id) || id.len() > 0 && spec_matches(
            pattern,
            id.drop_first(),
        )
    } else {
        id.len() > 0 && pattern[0] == id[0] && spec_matches(pattern.drop_first(), id.drop_first())
    }
}

/// CL-18. Whether a pattern matches every user ID of the specification's
/// grammar (ID-6).
pub closed spec fn spec_names_everybody(pattern: Seq<u8>) -> bool {
    forall|id: Seq<u8>| user_id_compliant(id) ==> #[trigger] spec_matches(pattern, id)
}

/// CL-22. What a word names. A word that starts with `@` and holds a `*` is a
/// pattern, though an old user ID may hold a `*` too, and so is exactly
/// `*`, but no run of several.
pub closed spec fn spec_target(word: Seq<u8>) -> Target {
    if word.len() > 0 && word[0] == b'@' && word.contains(b'*') || word.len() == 1 && word[0]
        == b'*' {
        Target::Pattern
    } else if user_id_acceptable(word) {
        Target::User
    } else if room_alias_ok(word) || room_id_ok(word) {
        Target::Room
    } else {
        Target::Bare
    }
}

/// What a flag takes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Takes {
    /// No value. Given twice, it says what it says given once.
    Nothing,
    /// One value. Given twice, it is refused.
    One,
    /// A value each time, and it may be given any number of times.
    Many,
}

/// One flag of a command.
#[derive(Clone, Copy)]
pub struct Flag<'a> {
    /// The name typed behind `--`, without the dashes. A name that is empty,
    /// starts with `-`, or holds `=` or white space can never be typed: no
    /// long flag finds it, cut short or whole, and the flag is given by its
    /// letter alone. An empty name is how a table says that there is none.
    /// A table names its flags in letters, digits and `-` of ASCII: what CL-8
    /// says of hidden flags is not proved for a name with other white space.
    pub long: &'a [u8],
    /// The letter typed behind `-`, a letter of ASCII. No other byte is ever
    /// read as one.
    pub short: Option<u8>,
    /// What it takes.
    pub takes: Takes,
}

/// Which words behind the name are a command's arguments. A mention counts by
/// its first byte, as any word does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Arguments {
    /// None.
    None,
    /// People: the words that start with `@`.
    People {
        /// How many it cannot do without.
        least: usize,
        /// How many there may be, or `None` for any number.
        most: Option<usize>,
    },
    /// Rooms: the words that start with `#` or `!`.
    Rooms {
        /// How many it cannot do without.
        least: usize,
        /// How many there may be, or `None` for any number.
        most: Option<usize>,
    },
}

/// What follows a command's arguments.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Follows {
    /// Nothing.
    Nothing,
    /// A message, whose text is not looked at. A command with neither flags
    /// nor arguments reads none, and its message starts at the first byte that
    /// is not white space.
    Message {
        /// Whether the command cannot do without one.
        needed: bool,
    },
    /// A reason, in which nothing may look like a flag unless `--` stands
    /// before the reason or the word stands in quotation marks.
    Reason {
        /// Whether the command cannot do without one.
        needed: bool,
        /// The flag that gives the reason too, by its place in the table. Only
        /// one of the two may be there, and either is enough.
        flag: Option<usize>,
    },
}

/// What a command takes behind its name.
#[derive(Clone, Copy)]
pub struct Table<'a> {
    /// Its flags. Of two with one name or one letter, the first counts.
    pub flags: &'a [Flag<'a>],
    /// Its arguments.
    pub arguments: Arguments,
    /// What follows them.
    pub follows: Follows,
}

/// What a span of the draft holds of the draft's mentions.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Holds {
    /// No byte of a mention.
    Text,
    /// Exactly the mention at this place of the mention list.
    Mention(usize),
    /// A mention and something beside it, such as a comma or quotation marks,
    /// or a part of one. It names nobody and no room: what it looks like as
    /// text may be another's ID.
    Mixed,
}

/// The bytes of the draft from `start` up to `end`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// The offset of the first byte.
    pub start: usize,
    /// The offset after the last byte.
    pub end: usize,
    /// What it holds of the mentions.
    pub holds: Holds,
}

/// One flag as it was given.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Given {
    /// Its place in the command's table.
    pub flag: usize,
    /// Its value, quotation marks included, exactly where the flag takes one.
    pub value: Option<Span>,
}

/// What a command was given.
pub struct Reading {
    /// The flags, in the draft's order.
    pub flags: Vec<Given>,
    /// The arguments, in the draft's order.
    pub args: Vec<Span>,
    /// Where the message or the reason starts, if there is one. It runs to
    /// the draft's end and is taken as it was typed.
    pub rest: Option<usize>,
}

/// What is wrong with a command. `flag` is a place in the command's table.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MistakeKind {
    /// The command has no such flag. The span is the flag as typed, dashes
    /// included, or the one letter; or, where a mention stands in the flag's
    /// name or for a letter, the name or the rest of the word with it.
    UnknownFlag,
    /// More than one flag's name begins so. The span is the flag as typed.
    AmbiguousFlag,
    /// The flag takes a value, and the draft ends. The span is the flag as
    /// typed, dashes included, or its letter.
    MissingValue {
        /// The flag.
        flag: usize,
    },
    /// The flag takes no value, and `=` follows it. The span is the flag as
    /// typed.
    UnwantedValue {
        /// The flag.
        flag: usize,
    },
    /// The flag takes one value and was given before. The span is the flag as
    /// typed, dashes included, or its letter.
    RepeatedFlag {
        /// The flag.
        flag: usize,
    },
    /// The flag's value stands in a word of its own that starts with `-` or
    /// looks like a flag, or something in it looks like a flag behind white
    /// space that parts no words. The span is what does, up to the word's end.
    /// `--flag="-word"` says it.
    DashValue {
        /// The flag.
        flag: usize,
    },
    /// The flag's value starts with a quotation mark that nothing closes. The
    /// span runs from the mark to the draft's end.
    UnclosedQuote {
        /// The flag.
        flag: usize,
    },
    /// Something stands right behind the closing mark of the flag's value.
    /// The span is what does.
    TextBehindQuote {
        /// The flag.
        flag: usize,
    },
    /// Something in the reason looks like a flag, at the start of a word or
    /// behind white space that parts no words. The span is what does, up to
    /// the word's end.
    FlagInReason,
    /// The flag gives the reason, and a reason stands behind the arguments
    /// too. The span is that reason, up to the draft's end.
    ReasonTwice {
        /// The flag.
        flag: usize,
    },
    /// The command has all the arguments it may have, and here is another.
    /// The span is that word.
    TooMany,
    /// The word is no argument, or stands behind `--`, and the command takes
    /// nothing else. The span is that word.
    NoPlace,
    /// Nothing else is wrong, but the command has fewer arguments than it
    /// needs. The span is empty, at the draft's end, as for the next two.
    MissingArguments,
    /// Nothing else is wrong, but the command needs a message.
    MissingMessage,
    /// Nothing else is wrong, but the command needs a reason, and neither one
    /// stands behind the arguments nor did a flag give one.
    MissingReason,
    /// Not a mistake of the user's: `from` lies past the draft's end, or the
    /// mentions are not the draft's. The span is empty, at 0.
    Malformed,
}

/// The first mistake in a command.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Mistake {
    /// What is wrong.
    pub kind: MistakeKind,
    /// Where.
    pub span: Span,
}

/// What stands at the caret of a command.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Nothing that completes: a mistake stands before the caret or in its
    /// word, or the caret does not stand in the command's text.
    Nothing,
    /// A flag that is being typed: a `-` alone, `--`, or a name or letters
    /// behind them with no value yet.
    Flag {
        /// The offset of its first dash.
        start: usize,
    },
    /// The value of a flag.
    Value {
        /// The flag's place in the command's table.
        flag: usize,
        /// The offset of the value's first byte, a quotation mark included;
        /// the caret, while nothing of the value is typed.
        start: usize,
    },
    /// An argument that is being typed.
    Argument {
        /// The offset of its first byte.
        start: usize,
    },
    /// Between two words, where the next one may start.
    Between {
        /// Whether it may be an argument.
        argument: bool,
    },
    /// In the message or the reason.
    Rest {
        /// The offset of its first byte.
        start: usize,
    },
}

/// What stands at the caret, and which flags to offer there.
pub struct Spot {
    /// What stands there.
    pub place: Place,
    /// The flags that may still be given, by their places in the command's
    /// table, rising. Empty where no flag may stand.
    pub open: Vec<usize>,
}

/// The name of a command behind white space: the bytes from `start` up to
/// `end`, without the slash.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Name {
    /// The offset of its first byte.
    pub start: usize,
    /// The offset after its last byte.
    pub end: usize,
}

/// What an argument, or a value that names a person or a room, names.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A user, by a whole user ID.
    User,
    /// A room, by a whole address or room ID.
    Room,
    /// The members whose user IDs the pattern matches.
    Pattern,
    /// Nobody and no room for certain: a bare name, a part of an ID, or
    /// anything else. It is refused, never guessed at.
    Bare,
}

/// A flag, its name as a sequence.
pub ghost struct FlagModel {
    /// [`Flag::long`].
    pub long: Seq<u8>,
    /// [`Flag::short`].
    pub short: Option<u8>,
    /// [`Flag::takes`].
    pub takes: Takes,
}

/// A table, its flags as a sequence.
pub ghost struct TableModel {
    /// [`Table::flags`].
    pub flags: Seq<FlagModel>,
    /// [`Table::arguments`].
    pub arguments: Arguments,
    /// [`Table::follows`].
    pub follows: Follows,
}

/// A reading, its lists as sequences.
pub ghost struct ReadingModel {
    /// [`Reading::flags`].
    pub flags: Seq<Given>,
    /// [`Reading::args`].
    pub args: Seq<Span>,
    /// [`Reading::rest`].
    pub rest: Option<usize>,
}

/// A spot, its list as a sequence.
pub ghost struct SpotModel {
    /// [`Spot::place`].
    pub place: Place,
    /// [`Spot::open`].
    pub open: Seq<usize>,
}

/// How far a command was read: the words before `at`.
pub ghost struct Reader {
    /// Where the next word is looked for.
    pub at: int,
    /// The flags given so far.
    pub flags: Seq<Given>,
    /// The arguments so far.
    pub args: Seq<Span>,
    /// Whether `--` ended the flags and the arguments.
    pub ended: bool,
}

/// What one word of a command comes to.
pub ghost enum WordStep {
    /// The reader goes on from here.
    Next(Reader),
    /// The message or the reason starts with this word.
    Rest,
    /// The word is a mistake.
    Wrong(Mistake),
}

/// What a long name stands for.
pub ghost enum Found {
    /// The flag at this place of the table.
    Flag(int),
    /// No flag.
    Unknown,
    /// More than one.
    Ambiguous,
}

/// Where a value ends.
pub ghost enum ValueEnd {
    /// At this offset.
    At(int),
    /// Nowhere: its quotation mark is not closed.
    Unclosed,
    /// Its quotation is closed, and something stands right behind it, here.
    Behind(int),
    /// It is no quotation, and something in it looks like a flag, here.
    Flag(int),
}

impl View for Flag<'_> {
    type V = FlagModel;

    open spec fn view(&self) -> FlagModel {
        FlagModel { long: self.long@, short: self.short, takes: self.takes }
    }
}

impl View for Table<'_> {
    type V = TableModel;

    open spec fn view(&self) -> TableModel {
        TableModel {
            flags: self.flags@.map_values(|flag: Flag<'_>| flag@),
            arguments: self.arguments,
            follows: self.follows,
        }
    }
}

impl View for Reading {
    type V = ReadingModel;

    open spec fn view(&self) -> ReadingModel {
        ReadingModel { flags: self.flags@, args: self.args@, rest: self.rest }
    }
}

impl View for Spot {
    type V = SpotModel;

    open spec fn view(&self) -> SpotModel {
        SpotModel { place: self.place, open: self.open@ }
    }
}

/// A command's flags in the specification's words.
spec fn spec_models(flags: Seq<Flag<'_>>) -> Seq<FlagModel> {
    flags.map_values(|flag: Flag<'_>| flag@)
}

/// Where a value ends, as [`ValueEnd`] says it.
enum Reach {
    /// At this offset.
    At(usize),
    /// Nowhere: its quotation mark is not closed.
    Unclosed,
    /// Its quotation is closed, and something stands right behind it, here.
    Behind(usize),
    /// It is no quotation, and something in it looks like a flag, here.
    Flag(usize),
}

impl Reach {
    /// The end in the specification's words.
    spec fn model(self) -> ValueEnd {
        match self {
            Reach::At(at) => ValueEnd::At(at as int),
            Reach::Unclosed => ValueEnd::Unclosed,
            Reach::Behind(at) => ValueEnd::Behind(at as int),
            Reach::Flag(at) => ValueEnd::Flag(at as int),
        }
    }
}

/// What one word came to, as [`WordStep`] says it; the state holds the reader
/// that goes on.
enum Step {
    /// The reader goes on.
    Next,
    /// The message or the reason starts with this word.
    Rest,
    /// The word is a mistake.
    Wrong(Mistake),
}

/// How far a command was read, as [`Reader`] says it, with a place in the
/// mentions that only moves on: every mention before it ends at `at` or before.
struct State {
    /// Where the next word is looked for.
    at: usize,
    /// A place in the mentions.
    place: usize,
    /// The flags given so far.
    flags: Vec<Given>,
    /// The arguments so far.
    args: Vec<Span>,
    /// Whether `--` ended the flags and the arguments.
    ended: bool,
}

impl State {
    /// The reader in the specification's words.
    spec fn reader(self) -> Reader {
        Reader { at: self.at as int, flags: self.flags@, args: self.args@, ended: self.ended }
    }
}

/// Whether no mention is empty and each ends where the next one starts or
/// before it: [`spec_fits`] without the text's length.
pub(crate) open spec fn spec_apart(mentions: Seq<Mention>) -> bool {
    &&& forall|i: int| 0 <= i < mentions.len() ==> (#[trigger] mentions[i]).start < mentions[i].end
    &&& forall|i: int, j: int|
        0 <= i < j < mentions.len() ==> (#[trigger] mentions[i]).end <= (
        #[trigger] mentions[j]).start
}

/// Whether every mention before `place` ends at `at` or before.
pub(crate) open spec fn spec_passed(mentions: Seq<Mention>, place: int, at: int) -> bool {
    &&& 0 <= place <= mentions.len()
    &&& forall|i: int| 0 <= i < place ==> (#[trigger] mentions[i]).end <= at
}

/// Whether a byte is white space (CL-1).
pub(crate) fn space(byte: u8) -> (r: bool)
    ensures
        r == spec_space(byte),
{
    byte == 0x20 || byte == 0x09 || byte == 0x0a || byte == 0x0d
}

/// Whether a byte is a letter of ASCII (CL-3).
fn letter(byte: u8) -> (r: bool)
    ensures
        r == spec_letter(byte),
{
    b'a' <= byte && byte <= b'z' || b'A' <= byte && byte <= b'Z'
}

/// Whether a byte is a digit of ASCII (CL-3).
fn digit(byte: u8) -> (r: bool)
    ensures
        r == spec_digit(byte),
{
    b'0' <= byte && byte <= b'9'
}

/// Whether three bytes are white space that parts no words (CL-8).
fn wide_three(a: u8, b: u8, c: u8) -> (r: bool)
    ensures
        r == spec_wide_three(a, b, c),
{
    a == 0xe1 && b == 0x9a && c == 0x80 || a == 0xe2 && b == 0x80 && (0x80 <= c && c <= 0x8b || c
        == 0xa8 || c == 0xa9 || c == 0xaf) || a == 0xe2 && b == 0x81 && c == 0x9f || a == 0xe3 && b
        == 0x80 && c == 0x80 || a == 0xef && b == 0xbb && c == 0xbf
}

/// How many bytes the white space at `at` has that parts no words (CL-8).
pub(crate) fn wide(text: &[u8], at: usize) -> (r: usize)
    ensures
        r == spec_wide(text@, at as int),
{
    let len = text.len();
    if at >= len {
        return 0;
    }
    let first = text[at];
    if first == 0x0b || first == 0x0c {
        1
    } else if len - at > 1 && first == 0xc2 && text[at + 1] == 0xa0 {
        2
    } else if len - at > 2 && wide_three(first, text[at + 1], text[at + 2]) {
        3
    } else {
        0
    }
}

/// Whether white space that parts no words ends right before `at` (CL-8).
fn behind_wide(text: &[u8], at: usize) -> (r: bool)
    ensures
        r == spec_behind_wide(text@, at as int),
{
    at >= 1 && wide(text, at - 1) == 1 || at >= 2 && wide(text, at - 2) == 2 || at >= 3 && wide(
        text,
        at - 3,
    ) == 3
}

/// Whether a dash stands at `at` that was made longer (CL-8).
fn long_dash(text: &[u8], at: usize) -> (r: bool)
    ensures
        r == spec_long_dash(text@, at as int),
{
    if at >= text.len() || text.len() - at < 3 || text[at] != 0xe2 {
        return false;
    }
    let last = text[at + 2];
    text[at + 1] == 0x80 && 0x90 <= last && last <= 0x95 || text[at + 1] == 0x88 && last == 0x92
}

/// Whether a mention holds the byte at `at` (CL-1). `place` moves on past the
/// mentions that end before it.
fn held(mentions: &[Mention], place: &mut usize, at: usize) -> (r: bool)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, *old(place) as int, at as int),
    ensures
        r == spec_covered(mentions@, at as int),
        spec_passed(mentions@, *final(place) as int, at as int),
{
    let mut i = *place;
    while i < mentions.len() && mentions[i].end <= at
        invariant
            spec_apart(mentions@),
            spec_passed(mentions@, i as int, at as int),
        decreases mentions@.len() - i,
    {
        i += 1;
    }
    *place = i;
    proof {
        lemma_held(mentions@, i as int, at as int);
    }
    i < mentions.len() && mentions[i].start <= at
}

/// Whether the byte at `at` parts two words (CL-1).
pub(crate) fn parts(text: &[u8], mentions: &[Mention], place: &mut usize, at: usize) -> (r: bool)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, *old(place) as int, at as int),
        at < text@.len(),
    ensures
        r == spec_break(text@, mentions@, at as int),
        spec_passed(mentions@, *final(place) as int, at as int),
{
    space(text[at]) && !held(mentions, place, at)
}

/// Where the next word from `from` on starts, or the text's end (CL-1).
pub(crate) fn word_start(text: &[u8], mentions: &[Mention], place: &mut usize, from: usize) -> (at:
    usize)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, *old(place) as int, from as int),
        from <= text@.len(),
    ensures
        at == spec_word_start(text@, mentions@, from as int),
        from <= at <= text@.len(),
        at < text@.len() ==> !spec_break(text@, mentions@, at as int),
        spec_passed(mentions@, *final(place) as int, at as int),
{
    let mut at = from;
    while at < text.len()
        invariant
            spec_apart(mentions@),
            spec_passed(mentions@, *place as int, at as int),
            from <= at <= text@.len(),
            spec_word_start(text@, mentions@, from as int) == spec_word_start(
                text@,
                mentions@,
                at as int,
            ),
        decreases text@.len() - at,
    {
        if !parts(text, mentions, place, at) {
            return at;
        }
        at += 1;
    }
    at
}

/// Where the word that holds `from` ends (CL-1).
pub(crate) fn word_end(text: &[u8], mentions: &[Mention], place: &mut usize, from: usize) -> (at:
    usize)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, *old(place) as int, from as int),
        from <= text@.len(),
    ensures
        at == spec_word_end(text@, mentions@, from as int),
        from <= at <= text@.len(),
        spec_passed(mentions@, *final(place) as int, at as int),
{
    let mut at = from;
    while at < text.len()
        invariant
            spec_apart(mentions@),
            spec_passed(mentions@, *place as int, at as int),
            from <= at <= text@.len(),
            spec_word_end(text@, mentions@, from as int) == spec_word_end(
                text@,
                mentions@,
                at as int,
            ),
        decreases text@.len() - at,
    {
        if parts(text, mentions, place, at) {
            return at;
        }
        at += 1;
    }
    at
}

/// Where a long flag's name ends (CL-2).
fn name_end(text: &[u8], mentions: &[Mention], place: &mut usize, from: usize) -> (at: usize)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, *old(place) as int, from as int),
        from <= text@.len(),
    ensures
        at == spec_name_end(text@, mentions@, from as int),
        from <= at <= text@.len(),
        spec_passed(mentions@, *final(place) as int, at as int),
{
    let mut at = from;
    while at < text.len()
        invariant
            spec_apart(mentions@),
            spec_passed(mentions@, *place as int, at as int),
            from <= at <= text@.len(),
            spec_name_end(text@, mentions@, from as int) == spec_name_end(
                text@,
                mentions@,
                at as int,
            ),
        decreases text@.len() - at,
    {
        if parts(text, mentions, place, at) || text[at] == b'=' && !held(mentions, place, at) {
            return at;
        }
        at += 1;
    }
    at
}

/// Where the character that starts before `from` ends (CL-10).
fn char_end(text: &[u8], from: usize) -> (at: usize)
    requires
        from <= text@.len(),
    ensures
        at == spec_char_end(text@, from as int),
        from <= at <= text@.len(),
{
    let mut at = from;
    while at < text.len() && 0x80 <= text[at] && text[at] < 0xc0
        invariant
            from <= at <= text@.len(),
            spec_char_end(text@, from as int) == spec_char_end(text@, at as int),
        decreases text@.len() - at,
    {
        at += 1;
    }
    at
}

/// The span from `start` up to `end` (CL-10). `place` is one the mentions
/// before `start` lie before.
pub(crate) fn span(mentions: &[Mention], place: usize, start: usize, end: usize) -> (r: Span)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, place as int, start as int),
        start <= end,
    ensures
        r == spec_span(mentions@, start as int, end as int),
{
    let mut i = place;
    while i < mentions.len() && mentions[i].end <= start
        invariant
            spec_apart(mentions@),
            spec_passed(mentions@, i as int, start as int),
        decreases mentions@.len() - i,
    {
        i += 1;
    }
    proof {
        lemma_holds(mentions@, i as int, start as int, end as int, mentions@.len() as int);
    }
    let holds = if i >= mentions.len() || mentions[i].start >= end {
        Holds::Text
    } else if mentions[i].start == start && mentions[i].end == end {
        Holds::Mention(i)
    } else {
        Holds::Mixed
    };
    Span { start, end, holds }
}

/// The span from `start` to the end of the word that holds it. `place` moves
/// on to that end.
fn word_span(text: &[u8], mentions: &[Mention], place: &mut usize, start: usize) -> (r: Span)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, *old(place) as int, start as int),
        start <= text@.len(),
    ensures
        r == spec_span(mentions@, start as int, spec_word_end(text@, mentions@, start as int)),
        r.end == spec_word_end(text@, mentions@, start as int),
        start <= r.end <= text@.len(),
        spec_passed(mentions@, *final(place) as int, r.end as int),
{
    let before = *place;
    let end = word_end(text, mentions, place, start);
    span(mentions, before, start, end)
}

/// Whether the word that starts at `at` is a flag, where one may stand (CL-3).
fn flag_word(text: &[u8], mentions: &[Mention], place: &mut usize, at: usize) -> (r: bool)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, *old(place) as int, at as int),
        at < text@.len(),
    ensures
        r == spec_flag_word(text@, mentions@, at as int),
        spec_passed(mentions@, *final(place) as int, at as int),
{
    if text[at] != b'-' || text.len() - at < 2 || held(mentions, place, at) {
        return false;
    }
    if !space(text[at + 1]) && !digit(text[at + 1]) {
        return true;
    }
    let mut ahead = *place;
    held(mentions, &mut ahead, at + 1)
}

/// Whether what stands at `at` looks like a flag where none may stand (CL-8).
fn looks(text: &[u8], mentions: &[Mention], place: &mut usize, at: usize) -> (r: bool)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, *old(place) as int, at as int),
        at < text@.len(),
    ensures
        r == spec_looks(text@, mentions@, at as int),
        spec_passed(mentions@, *final(place) as int, at as int),
{
    let len = text.len();
    let like = if text[at] == b'-' {
        len - at > 1 && (text[at + 1] == b'-' || letter(text[at + 1]))
    } else {
        long_dash(text, at) && len - at > 3 && (text[at + 3] == b'-' || letter(text[at + 3])
            || long_dash(text, at + 3))
    };
    like && !held(mentions, place, at)
}

/// Whether a long name can be typed (CL-2).
fn typable(long: &[u8]) -> (r: bool)
    ensures
        r == spec_typable(long@),
{
    if long.is_empty() || long[0] == b'-' {
        return false;
    }
    let mut at: usize = 0;
    while at < long.len()
        invariant
            at <= long@.len(),
            spec_typable_from(long@, 0) == spec_typable_from(long@, at as int),
        decreases long@.len() - at,
    {
        if long[at] == b'=' || space(long[at]) {
            return false;
        }
        at += 1;
    }
    true
}

/// Whether `long` starts with `name`.
fn starts(long: &[u8], name: &[u8]) -> (r: bool)
    ensures
        r <==> name@.len() <= long@.len() && long@.subrange(0, name@.len() as int) == name@,
{
    if name.len() > long.len() {
        return false;
    }
    let mut at: usize = 0;
    while at < name.len()
        invariant
            at <= name@.len() <= long@.len(),
            forall|i: int| 0 <= i < at ==> long@[i] == name@[i],
        decreases name@.len() - at,
    {
        if long[at] != name[at] {
            return false;
        }
        at += 1;
    }
    proof {
        assert(long@.subrange(0, name@.len() as int) =~= name@);
    }
    true
}

/// The flag a long name stands for, or why it stands for none (CL-2).
fn find_long(flags: &[Flag<'_>], name: &[u8]) -> (r: Result<usize, MistakeKind>)
    ensures
        match spec_find_long(spec_models(flags@), name@) {
            Found::Flag(flag) => r == Ok::<usize, MistakeKind>(flag as usize) && 0 <= flag
                < flags@.len(),
            Found::Unknown => r == Err::<usize, MistakeKind>(MistakeKind::UnknownFlag),
            Found::Ambiguous => r == Err::<usize, MistakeKind>(MistakeKind::AmbiguousFlag),
        },
{
    if name.is_empty() {
        return Err(MistakeKind::UnknownFlag);
    }
    let ghost models = spec_models(flags@);
    let mut begun: Option<usize> = None;
    let mut more = false;
    let mut i: usize = 0;
    while i < flags.len()
        invariant
            name@.len() > 0,
            models == spec_models(flags@),
            i <= flags@.len(),
            spec_named(models, name@, 0) == spec_named(models, name@, i as int),
            match begun {
                None => !more && spec_begun(models, name@, 0) == spec_begun(
                    models,
                    name@,
                    i as int,
                ),
                Some(first) => first < i && spec_begun(models, name@, 0) == Some(first as int) && (
                if more {
                    spec_begun(models, name@, first + 1) is Some
                } else {
                    spec_begun(models, name@, first + 1) == spec_begun(models, name@, i as int)
                }),
            },
        decreases flags@.len() - i,
    {
        let long = flags[i].long;
        proof {
            if long@.len() == name@.len() {
                assert(long@.subrange(0, name@.len() as int) =~= long@);
            }
        }
        if starts(long, name) && typable(long) {
            if long.len() == name.len() {
                return Ok(i);
            }
            if begun.is_some() {
                more = true;
            } else {
                begun = Some(i);
            }
        }
        i += 1;
    }
    match begun {
        None => Err(MistakeKind::UnknownFlag),
        Some(first) => if more {
            Err(MistakeKind::AmbiguousFlag)
        } else {
            Ok(first)
        },
    }
}

/// The first flag with this short letter (CL-3).
fn find_short(flags: &[Flag<'_>], byte: u8) -> (r: Option<usize>)
    ensures
        match spec_find_short(spec_models(flags@), byte, 0) {
            Some(flag) => r == Some(flag as usize) && 0 <= flag < flags@.len(),
            None => r is None,
        },
{
    if !letter(byte) {
        return None;
    }
    let mut i: usize = 0;
    while i < flags.len()
        invariant
            spec_letter(byte),
            i <= flags@.len(),
            spec_find_short(spec_models(flags@), byte, 0) == spec_find_short(
                spec_models(flags@),
                byte,
                i as int,
            ),
        decreases flags@.len() - i,
    {
        let own = match flags[i].short {
            Some(short) => short == byte,
            None => false,
        };
        if own {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Whether a quotation starts at `at` (CL-5).
pub(crate) fn quoted(text: &[u8], mentions: &[Mention], place: &mut usize, at: usize) -> (r: bool)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, *old(place) as int, at as int),
    ensures
        r == spec_quoted(text@, mentions@, at as int),
        spec_passed(mentions@, *final(place) as int, at as int),
{
    at < text.len() && (text[at] == b'"' || text[at] == b'\'') && !held(mentions, place, at)
}

/// Whether the byte at `at` is a backslash that stands for the byte behind it
/// (CL-5).
fn escapes(
    text: &[u8],
    mentions: &[Mention],
    place: &mut usize,
    mark: u8,
    at: usize,
    end: usize,
) -> (r: bool)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, *old(place) as int, at as int),
        at < end <= text@.len(),
    ensures
        r == spec_escapes(text@, mentions@, mark, at as int, end as int),
        spec_passed(mentions@, *final(place) as int, at as int + 1),
{
    end - at > 1 && text[at] == b'\\' && (text[at + 1] == mark || text[at + 1] == b'\\') && !held(
        mentions,
        place,
        at,
    ) && !held(mentions, place, at + 1)
}

/// Where a quotation that `mark` began ends (CL-5).
pub(crate) fn close(
    text: &[u8],
    mentions: &[Mention],
    place: &mut usize,
    mark: u8,
    from: usize,
) -> (r: Option<usize>)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, *old(place) as int, from as int),
        from <= text@.len(),
    ensures
        match spec_close(text@, mentions@, mark, from as int) {
            Some(at) => r == Some(at as usize) && from <= at < text@.len(),
            None => r is None,
        },
        r matches Some(at) ==> spec_passed(mentions@, *final(place) as int, at as int),
{
    let mut at = from;
    while at < text.len()
        invariant
            spec_apart(mentions@),
            spec_passed(mentions@, *place as int, at as int),
            from <= at <= text@.len(),
            spec_close(text@, mentions@, mark, from as int) == spec_close(
                text@,
                mentions@,
                mark,
                at as int,
            ),
        decreases text@.len() - at,
    {
        if text[at] == mark && !held(mentions, place, at) {
            return Some(at);
        }
        if escapes(text, mentions, place, mark, at, text.len()) {
            at += 2;
        } else {
            at += 1;
        }
    }
    None
}

/// What the value that starts at `from` without a quotation comes to (CL-4,
/// CL-8). It looks for the word's end and for a flag in one pass.
fn plain_value(text: &[u8], mentions: &[Mention], place: &mut usize, from: usize) -> (r: Reach)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, *old(place) as int, from as int),
        from <= text@.len(),
    ensures
        r.model() == spec_plain_value(text@, mentions@, from as int),
        match r {
            Reach::At(at) => from <= at <= text@.len() && spec_passed(
                mentions@,
                *final(place) as int,
                at as int,
            ),
            Reach::Flag(at) => from <= at < text@.len() && spec_passed(
                mentions@,
                *final(place) as int,
                at as int,
            ),
            _ => false,
        },
{
    let ghost end = spec_word_end(text@, mentions@, from as int);
    let mut at = from;
    while at < text.len()
        invariant
            spec_apart(mentions@),
            spec_passed(mentions@, *place as int, at as int),
            from <= at <= text@.len(),
            end == spec_word_end(text@, mentions@, from as int),
            end == spec_word_end(text@, mentions@, at as int),
            spec_hidden_flag(text@, mentions@, from as int, end) == spec_hidden_flag(
                text@,
                mentions@,
                at as int,
                end,
            ),
        decreases text@.len() - at,
    {
        if parts(text, mentions, place, at) {
            return Reach::At(at);
        }
        proof {
            lemma_word_end(text@, mentions@, at + 1);
        }
        if looks(text, mentions, place, at) && behind_wide(text, at) {
            return Reach::Flag(at);
        }
        at += 1;
    }
    Reach::At(at)
}

/// What the value that starts at `at` comes to (CL-4, CL-5).
fn value_end(text: &[u8], mentions: &[Mention], place: &mut usize, at: usize) -> (r: Reach)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, *old(place) as int, at as int),
        at <= text@.len(),
    ensures
        r.model() == spec_value(text@, mentions@, at as int),
        match r {
            Reach::At(end) => at <= end <= text@.len() && spec_passed(
                mentions@,
                *final(place) as int,
                end as int,
            ),
            Reach::Unclosed => at < text@.len(),
            Reach::Behind(end) | Reach::Flag(end) => at <= end < text@.len() && spec_passed(
                mentions@,
                *final(place) as int,
                end as int,
            ),
        },
{
    if !quoted(text, mentions, place, at) {
        return plain_value(text, mentions, place, at);
    }
    match close(text, mentions, place, text[at], at + 1) {
        None => Reach::Unclosed,
        Some(mark) => if mark + 1 < text.len() && !parts(text, mentions, place, mark + 1) {
            Reach::Behind(mark + 1)
        } else {
            Reach::At(mark + 1)
        },
    }
}

/// Whether `flag` was given already (CL-8).
fn was_given(given: &[Given], flag: usize) -> (r: bool)
    ensures
        r == spec_was_given(given@, flag as int),
{
    let mut i: usize = 0;
    while i < given.len()
        invariant
            i <= given@.len(),
            forall|j: int| 0 <= j < i ==> (#[trigger] given@[j]).flag != flag,
        decreases given@.len() - i,
    {
        if given[i].flag == flag {
            proof {
                lemma_was_given(given@, flag as int);
            }
            return true;
        }
        i += 1;
    }
    proof {
        lemma_was_given(given@, flag as int);
    }
    false
}

/// Whether giving `flag` now would be once too often (CL-8).
fn repeats(table: &Table<'_>, state: &State, flag: usize) -> (r: bool)
    requires
        flag < table.flags@.len(),
    ensures
        r == spec_repeats(table@, state.reader(), flag as int),
{
    matches!(table.flags[flag].takes, Takes::One) && was_given(state.flags.as_slice(), flag)
}

/// Whether the state's place in the mentions stands right for its offset, and
/// the offset in the text.
spec fn spec_ready(text: Seq<u8>, mentions: Seq<Mention>, state: State) -> bool {
    &&& state.at <= text.len()
    &&& spec_passed(mentions, state.place as int, state.at as int)
}

/// What a step makes of the state: the reader that the specification goes on
/// with, or the same mistake, with the flags given before it still in front.
spec fn spec_stepped(
    text: Seq<u8>,
    mentions: Seq<Mention>,
    before: State,
    after: State,
    wrong: Option<Mistake>,
    step: WordStep,
) -> bool {
    &&& before.flags@.is_prefix_of(after.flags@)
    &&& match wrong {
        Some(mistake) => step == WordStep::Wrong(mistake),
        None => step == WordStep::Next(after.reader()) && spec_ready(text, mentions, after),
    }
}

/// Gives `flag` the value that starts at `at` (CL-4). The state's place in the
/// mentions is one for `at`.
fn with_value(
    text: &[u8],
    mentions: &[Mention],
    state: &mut State,
    flag: usize,
    at: usize,
) -> (wrong: Option<Mistake>)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, old(state).place as int, at as int),
        at <= text@.len(),
    ensures
        spec_stepped(
            text@,
            mentions@,
            *old(state),
            *final(state),
            wrong,
            spec_with_value(text@, mentions@, old(state).reader(), flag as int, at as int),
        ),
{
    let start = state.place;
    let mut place = start;
    match value_end(text, mentions, &mut place, at) {
        Reach::At(end) => {
            let value = span(mentions, start, at, end);
            state.flags.push(Given { flag, value: Some(value) });
            state.at = end;
            state.place = place;
            None
        },
        Reach::Unclosed => Some(
            Mistake {
                kind: MistakeKind::UnclosedQuote { flag },
                span: span(mentions, start, at, text.len()),
            },
        ),
        Reach::Behind(behind) => Some(
            Mistake {
                kind: MistakeKind::TextBehindQuote { flag },
                span: word_span(text, mentions, &mut place, behind),
            },
        ),
        Reach::Flag(hidden) => Some(
            Mistake {
                kind: MistakeKind::DashValue { flag },
                span: word_span(text, mentions, &mut place, hidden),
            },
        ),
    }
}

/// Gives `flag`, typed as `written`, the value in the word behind `at` (CL-4,
/// CL-8).
fn with_next_word(
    text: &[u8],
    mentions: &[Mention],
    state: &mut State,
    flag: usize,
    written: Span,
    at: usize,
) -> (wrong: Option<Mistake>)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, old(state).place as int, at as int),
        at <= text@.len(),
    ensures
        spec_stepped(
            text@,
            mentions@,
            *old(state),
            *final(state),
            wrong,
            spec_with_next_word(
                text@,
                mentions@,
                old(state).reader(),
                flag as int,
                written,
                at as int,
            ),
        ),
{
    let mut place = state.place;
    let word = word_start(text, mentions, &mut place, at);
    if word >= text.len() {
        return Some(Mistake { kind: MistakeKind::MissingValue { flag }, span: written });
    }
    if text[word] == b'-' && !held(mentions, &mut place, word) || looks(
        text,
        mentions,
        &mut place,
        word,
    ) {
        return Some(
            Mistake {
                kind: MistakeKind::DashValue { flag },
                span: word_span(text, mentions, &mut place, word),
            },
        );
    }
    state.place = place;
    with_value(text, mentions, state, flag, word)
}

/// Reads the word at `at` that starts with `--` (CL-2, CL-4).
fn long_flag(
    table: &Table<'_>,
    text: &[u8],
    mentions: &[Mention],
    state: &mut State,
    at: usize,
) -> (wrong: Option<Mistake>)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, old(state).place as int, at as int),
        at + 2 <= text@.len(),
    ensures
        spec_stepped(
            text@,
            mentions@,
            *old(state),
            *final(state),
            wrong,
            spec_long_flag(table@, text@, mentions@, old(state).reader(), at as int),
        ),
{
    let start = state.place;
    let mut place = start;
    let end = name_end(text, mentions, &mut place, at + 2);
    let written = span(mentions, start, at, end);
    let joined = end < text.len() && text[end] == b'=';
    let found = if matches!(written.holds, Holds::Text) {
        find_long(table.flags, slice_subrange(text, at + 2, end))
    } else {
        Err(MistakeKind::UnknownFlag)
    };
    match found {
        Err(kind) => Some(Mistake { kind, span: written }),
        Ok(flag) => {
            if matches!(table.flags[flag].takes, Takes::Nothing) {
                if joined {
                    return Some(
                        Mistake { kind: MistakeKind::UnwantedValue { flag }, span: written },
                    );
                }
                state.flags.push(Given { flag, value: None });
                state.at = end;
                state.place = place;
                return None;
            }
            if repeats(table, state, flag) {
                return Some(Mistake { kind: MistakeKind::RepeatedFlag { flag }, span: written });
            }
            state.place = place;
            if joined {
                with_value(text, mentions, state, flag, end + 1)
            } else {
                with_next_word(text, mentions, state, flag, written, end)
            }
        },
    }
}

/// Reads the short letters from `from` on (CL-3, CL-4).
fn short_flags(
    table: &Table<'_>,
    text: &[u8],
    mentions: &[Mention],
    state: &mut State,
    from: usize,
) -> (wrong: Option<Mistake>)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, old(state).place as int, from as int),
        from <= text@.len(),
    ensures
        spec_stepped(
            text@,
            mentions@,
            *old(state),
            *final(state),
            wrong,
            spec_short_flags(table@, text@, mentions@, old(state).reader(), from as int),
        ),
{
    let mut at = from;
    let mut place = state.place;
    while at < text.len()
        invariant
            spec_apart(mentions@),
            spec_passed(mentions@, place as int, at as int),
            from <= at <= text@.len(),
            old(state).flags@.is_prefix_of(state.flags@),
            spec_short_flags(table@, text@, mentions@, old(state).reader(), from as int)
                == spec_short_flags(table@, text@, mentions@, state.reader(), at as int),
        decreases text@.len() - at,
    {
        if parts(text, mentions, &mut place, at) {
            state.at = at;
            state.place = place;
            return None;
        }
        if held(mentions, &mut place, at) {
            return Some(
                Mistake {
                    kind: MistakeKind::UnknownFlag,
                    span: word_span(text, mentions, &mut place, at),
                },
            );
        }
        let Some(flag) = find_short(table.flags, text[at]) else {
            let end = char_end(text, at + 1);
            return Some(
                Mistake { kind: MistakeKind::UnknownFlag, span: span(mentions, place, at, end) },
            );
        };
        if matches!(table.flags[flag].takes, Takes::Nothing) {
            state.flags.push(Given { flag, value: None });
            state.at = at + 1;
            at += 1;
        } else {
            let written = span(mentions, place, at, at + 1);
            if repeats(table, state, flag) {
                return Some(Mistake { kind: MistakeKind::RepeatedFlag { flag }, span: written });
            }
            state.place = place;
            if at + 1 < text.len() && !parts(text, mentions, &mut place, at + 1) {
                return with_value(text, mentions, state, flag, at + 1);
            }
            return with_next_word(text, mentions, state, flag, written, at + 1);
        }
    }
    state.at = at;
    state.place = place;
    None
}

/// Whether a word that starts with this byte is an argument (CL-6).
fn is_argument(arguments: Arguments, first: u8) -> (r: bool)
    ensures
        r == spec_is_argument(arguments, first),
{
    match arguments {
        Arguments::None => false,
        Arguments::People { .. } => first == b'@',
        Arguments::Rooms { .. } => first == b'#' || first == b'!',
    }
}

/// Whether the word that starts at `at` is `*` alone, as the first person
/// (CL-6). `count` is how many arguments stand before it.
fn everybody(
    arguments: Arguments,
    text: &[u8],
    mentions: &[Mention],
    place: usize,
    count: usize,
    at: usize,
) -> (r: bool)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, place as int, at as int),
        at < text@.len(),
        !spec_break(text@, mentions@, at as int),
    ensures
        r == spec_everybody(arguments, text@, mentions@, count as int, at as int),
{
    let mut ahead = place;
    proof {
        assert(text@.len() == text.len());
        reveal_with_fuel(spec_word_end, 3);
        if at + 1 < text@.len() {
            lemma_word_end(text@, mentions@, at + 2);
        }
    }
    matches!(arguments, Arguments::People { .. }) && takes_more(arguments, 0) && count == 0
        && text[at] == b'*' && !held(mentions, &mut ahead, at) && (at + 1 == text.len() || parts(
        text,
        mentions,
        &mut ahead,
        at + 1,
    ))
}

/// Whether a command that has `count` arguments takes one more (CL-6).
fn takes_more(arguments: Arguments, count: usize) -> (r: bool)
    ensures
        r == spec_takes_more(arguments, count as int),
{
    match arguments {
        Arguments::None => false,
        Arguments::People { most, .. } | Arguments::Rooms { most, .. } => match most {
            Some(most) => count < most,
            None => true,
        },
    }
}

/// Whether a command reads no flags and no arguments at all (CL-7).
fn bare_message(table: &Table<'_>) -> (r: bool)
    ensures
        r == spec_bare_message(table@),
{
    match (table.arguments, table.follows) {
        (Arguments::None, Follows::Message { .. }) => table.flags.is_empty(),
        _ => false,
    }
}

/// Reads the word that starts at `at` (CL-1 to CL-8). The state's place in the
/// mentions is one for `at`.
fn word_step(
    table: &Table<'_>,
    text: &[u8],
    mentions: &[Mention],
    state: &mut State,
    at: usize,
) -> (step: Step)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, old(state).place as int, at as int),
        at < text@.len(),
        !spec_break(text@, mentions@, at as int),
    ensures
        old(state).flags@.is_prefix_of(final(state).flags@),
        match step {
            Step::Next => spec_word(table@, text@, mentions@, old(state).reader(), at as int)
                == WordStep::Next(final(state).reader()) && spec_ready(
                text@,
                mentions@,
                *final(state),
            ),
            Step::Rest => spec_word(table@, text@, mentions@, old(state).reader(), at as int)
                == WordStep::Rest && *final(state) == *old(state),
            Step::Wrong(mistake) => spec_word(
                table@,
                text@,
                mentions@,
                old(state).reader(),
                at as int,
            ) == WordStep::Wrong(mistake),
        },
{
    let mut place = state.place;
    proof {
        assert(text@.len() == text.len());
        lemma_two_dashes(text@, mentions@, at as int);
    }
    if !state.ended && !bare_message(table) {
        if flag_word(text, mentions, &mut place, at) {
            let mut ahead = place;
            let wrong = if text[at + 1] == b'-' && !held(mentions, &mut ahead, at + 1) {
                if at + 2 >= text.len() || parts(text, mentions, &mut ahead, at + 2) {
                    state.at = at + 2;
                    state.place = ahead;
                    state.ended = true;
                    None
                } else {
                    long_flag(table, text, mentions, state, at)
                }
            } else {
                short_flags(table, text, mentions, state, at + 1)
            };
            return match wrong {
                None => Step::Next,
                Some(mistake) => Step::Wrong(mistake),
            };
        }
        if is_argument(table.arguments, text[at]) || everybody(
            table.arguments,
            text,
            mentions,
            place,
            state.args.len(),
            at,
        ) {
            let word = word_span(text, mentions, &mut place, at);
            if !takes_more(table.arguments, state.args.len()) {
                return Step::Wrong(Mistake { kind: MistakeKind::TooMany, span: word });
            }
            state.args.push(word);
            state.at = word.end;
            state.place = place;
            return Step::Next;
        }
    }
    if matches!(table.follows, Follows::Nothing) {
        return Step::Wrong(
            Mistake { kind: MistakeKind::NoPlace, span: word_span(text, mentions, &mut place, at) },
        );
    }
    Step::Rest
}

/// The first place from `from` on in a reason that looks like a flag (CL-8). A
/// quotation is looked for once from each mark that starts a word, and such a
/// search ends at the next word that starts with the same mark, or before it.
fn flag_in(text: &[u8], mentions: &[Mention], place: &mut usize, from: usize) -> (r: Option<usize>)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, *old(place) as int, from as int),
        from <= text@.len(),
    ensures
        match spec_flag_in(text@, mentions@, from as int) {
            Some(flag) => r == Some(flag as usize) && from <= flag < text@.len(),
            None => r is None,
        },
        r matches Some(flag) ==> spec_passed(mentions@, *final(place) as int, flag as int),
{
    let mut at = from;
    loop
        invariant
            spec_apart(mentions@),
            spec_passed(mentions@, *place as int, at as int),
            from <= at <= text@.len(),
            spec_flag_in(text@, mentions@, from as int) == spec_flag_in(
                text@,
                mentions@,
                at as int,
            ),
        decreases text@.len() - at,
    {
        let word = word_start(text, mentions, place, at);
        if word >= text.len() {
            return None;
        }
        if looks(text, mentions, place, word) {
            return Some(word);
        }
        let mut ahead = *place;
        let reach = match value_end(text, mentions, &mut ahead, word) {
            Reach::At(end) => {
                *place = ahead;
                Reach::At(end)
            },
            _ => plain_value(text, mentions, place, word),
        };
        proof {
            lemma_plain_value(text@, mentions@, word as int);
        }
        match reach {
            Reach::At(end) => {
                at = end;
            },
            Reach::Flag(flag) => {
                return Some(flag);
            },
            _ => {
                return None;
            },
        }
    }
}

/// The flag that gave the command's reason, if one did (CL-8, CL-21).
fn reason_by(follows: Follows, given: &[Given]) -> (r: Option<usize>)
    ensures
        r is Some <==> spec_reason_given(follows, given@),
        r matches Some(flag) ==> spec_reason_flag(follows) == Some(flag),
{
    match follows {
        Follows::Reason { flag: Some(flag), .. } => if was_given(given, flag) {
            Some(flag)
        } else {
            None
        },
        _ => None,
    }
}

/// What is wrong with the message or the reason that starts at `at` (CL-8).
fn wrong_rest(table: &Table<'_>, text: &[u8], mentions: &[Mention], state: &State, at: usize) -> (r:
    Option<Mistake>)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, state.place as int, at as int),
        at < text@.len(),
    ensures
        r == spec_wrong_rest(table@, text@, mentions@, state.reader(), at as int),
{
    proof {
        assert(text@.len() == text.len());
    }
    if let Some(flag) = reason_by(table.follows, state.flags.as_slice()) {
        return Some(
            Mistake {
                kind: MistakeKind::ReasonTwice { flag },
                span: span(mentions, state.place, at, text.len()),
            },
        );
    }
    if !matches!(table.follows, Follows::Reason { .. }) || state.ended {
        return None;
    }
    let mut place = state.place;
    if let Some(flag) = flag_in(text, mentions, &mut place, at) {
        let span = word_span(text, mentions, &mut place, flag);
        return Some(Mistake { kind: MistakeKind::FlagInReason, span });
    }
    None
}

/// What a command was not given that it cannot do without (CL-21).
fn missing(table: &Table<'_>, reading: &Reading) -> (r: Option<MistakeKind>)
    ensures
        r == spec_missing(table@, reading@),
{
    let least = match table.arguments {
        Arguments::None => 0,
        Arguments::People { least, .. } | Arguments::Rooms { least, .. } => least,
    };
    if reading.args.len() < least {
        return Some(MistakeKind::MissingArguments);
    }
    if reading.rest.is_some() {
        return None;
    }
    match table.follows {
        Follows::Message { needed: true } => Some(MistakeKind::MissingMessage),
        Follows::Reason { needed: true, .. } => if reason_by(
            table.follows,
            reading.flags.as_slice(),
        ).is_none() {
            Some(MistakeKind::MissingReason)
        } else {
            None
        },
        _ => None,
    }
}

/// The flags of the table that may still be offered behind those given
/// (CL-13).
fn open_flags(flags: &[Flag<'_>], given: &[Given]) -> (r: Vec<usize>)
    ensures
        r@ == spec_open(spec_models(flags@), given@, flags@.len() as int),
{
    let mut open: Vec<usize> = Vec::new();
    let mut i: usize = 0;
    while i < flags.len()
        invariant
            i <= flags@.len(),
            open@ == spec_open(spec_models(flags@), given@, i as int),
        decreases flags@.len() - i,
    {
        let flag = &flags[i];
        let lettered = match flag.short {
            Some(short) => letter(short),
            None => false,
        };
        if (matches!(flag.takes, Takes::Many) || !was_given(given, i)) && (lettered || typable(
            flag.long,
        )) {
            open.push(i);
        }
        i += 1;
    }
    open
}

/// Whether something may complete at the caret (CL-13).
fn stands(text: &[u8], from: usize, mentions: &[Mention], caret: usize) -> (r: bool)
    ensures
        r == spec_stands(text@, from as int, mentions@, caret as int),
{
    if from > caret || caret > text.len() || !mentions_ok(text.len(), mentions) {
        proof {
            lemma_fits(text@.len() as int, mentions@);
        }
        return false;
    }
    let mut i: usize = 0;
    while i < mentions.len()
        invariant
            i <= mentions@.len(),
            forall|j: int|
                0 <= j < i ==> !((#[trigger] mentions@[j]).start < caret < mentions@[j].end),
        decreases mentions@.len() - i,
    {
        if mentions[i].start < caret && caret < mentions[i].end {
            return false;
        }
        i += 1;
    }
    proof {
        lemma_fits(text@.len() as int, mentions@);
    }
    caret != from || from == 0 || space(text[from - 1])
}

/// What the word from `at` to the caret, where `text` ends, is, though it is a
/// mistake so far (CL-13). `given` are the flags given before it.
fn spot_wrong(
    table: &Table<'_>,
    text: &[u8],
    mentions: &[Mention],
    place: usize,
    given: &[Given],
    at: usize,
    mistake: Mistake,
) -> (r: Spot)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, place as int, at as int),
        at <= text@.len(),
    ensures
        forall|before: Reader|
            before.flags == given@ ==> r@ == #[trigger] spec_spot_wrong(
                table@,
                text@,
                mentions@,
                before,
                at as int,
                mistake,
            ),
{
    let mut ahead = place;
    let typed = span(mentions, place, at, text.len());
    let naming = matches!(typed.holds, Holds::Text) && name_end(text, mentions, &mut ahead, at)
        >= text.len();
    let place = match mistake.kind {
        MistakeKind::UnclosedQuote { flag } => Place::Value { flag, start: mistake.span.start },
        MistakeKind::MissingValue { flag } => if naming {
            Place::Flag { start: at }
        } else {
            Place::Value { flag, start: text.len() }
        },
        MistakeKind::UnknownFlag
        | MistakeKind::AmbiguousFlag
        | MistakeKind::RepeatedFlag { .. } => if naming {
            Place::Flag { start: at }
        } else {
            Place::Nothing
        },
        _ => Place::Nothing,
    };
    let open = if matches!(place, Place::Flag { .. }) {
        open_flags(table.flags, given)
    } else {
        Vec::new()
    };
    Spot { place, open }
}

/// What the word from `at` to the caret, where `text` ends, was read as
/// (CL-13). `flags` are those given now, the first `count` of them before the
/// word, and `more` says whether it is an argument.
fn spot_read(table: &Table<'_>, flags: &[Given], count: usize, more: bool, at: usize) -> (r: Spot)
    requires
        count <= flags@.len(),
    ensures
        forall|before: Reader, after: Reader|
            before.flags == flags@.take(count as int) && after.flags == flags@ && more == (
            after.args.len() > before.args.len()) ==> r@ == #[trigger] spec_spot_read(
                table@,
                before,
                after,
                at as int,
            ),
{
    if more {
        return Spot { place: Place::Argument { start: at }, open: Vec::new() };
    }
    let last = if flags.len() > count {
        flags[flags.len() - 1]
    } else {
        Given { flag: 0, value: None }
    };
    match last.value {
        Some(value) => Spot {
            place: Place::Value { flag: last.flag, start: value.start },
            open: Vec::new(),
        },
        None => Spot {
            place: Place::Flag { start: at },
            open: open_flags(table.flags, slice_subrange(flags, 0, count)),
        },
    }
}

/// The bytes of a quotation by `mark` from `from` up to `end`, its escapes
/// resolved (CL-12).
fn unescaped(
    text: &[u8],
    mentions: &[Mention],
    from_place: usize,
    mark: u8,
    from: usize,
    end: usize,
) -> (r: Vec<u8>)
    requires
        spec_apart(mentions@),
        spec_passed(mentions@, from_place as int, from as int),
        from <= end <= text@.len(),
    ensures
        r@ == spec_unescaped(text@, mentions@, mark, from as int, end as int),
        r@.len() <= end - from,
{
    let mut place = from_place;
    let mut at = from;
    let mut bytes: Vec<u8> = Vec::new();
    while at < end
        invariant
            spec_apart(mentions@),
            spec_passed(mentions@, place as int, at as int),
            from <= at <= end <= text@.len(),
            bytes@.len() <= at - from,
            spec_unescaped(text@, mentions@, mark, from as int, end as int) == bytes@
                + spec_unescaped(text@, mentions@, mark, at as int, end as int),
        decreases end - at,
    {
        if escapes(text, mentions, &mut place, mark, at, end) {
            bytes.push(text[at + 1]);
            at += 2;
        } else {
            bytes.push(text[at]);
            at += 1;
        }
    }
    bytes
}

/// Where white space of any kind that starts the text ends (CL-15).
fn blank_end(text: &[u8]) -> (at: usize)
    ensures
        at == spec_blank_end(text@, 0),
        at <= text@.len(),
{
    let mut at: usize = 0;
    while at < text.len()
        invariant
            at <= text@.len(),
            spec_blank_end(text@, 0) == spec_blank_end(text@, at as int),
        decreases text@.len() - at,
    {
        let bytes = if space(text[at]) {
            1
        } else {
            wide(text, at)
        };
        if bytes == 0 {
            return at;
        }
        at += bytes;
    }
    at
}

/// Where the next white space of any kind from `from` on starts, or the text's
/// end (CL-15).
fn next_blank(text: &[u8], from: usize) -> (at: usize)
    requires
        from <= text@.len(),
    ensures
        at == spec_next_blank(text@, from as int),
        from <= at <= text@.len(),
{
    let mut at = from;
    while at < text.len() && !space(text[at]) && wide(text, at) == 0
        invariant
            from <= at <= text@.len(),
            spec_next_blank(text@, from as int) == spec_next_blank(text@, at as int),
        decreases text@.len() - at,
    {
        at += 1;
    }
    at
}

/// Whether what stands in `a` from `i` on is what stands in `b` from `j` on.
fn same_from(a: &[u8], i: usize, b: &[u8], j: usize) -> (r: bool)
    requires
        i <= a@.len(),
        j <= b@.len(),
    ensures
        r <==> a@.skip(i as int) =~= b@.skip(j as int),
{
    bytes_eq(slice_subrange(a, i, a.len()), slice_subrange(b, j, b.len()))
}

/// Whether a text holds a `*` (CL-22).
fn holds_star(text: &[u8]) -> (r: bool)
    ensures
        r == text@.contains(b'*'),
{
    let mut i: usize = 0;
    while i < text.len()
        invariant
            i <= text@.len(),
            forall|j: int| 0 <= j < i ==> text@[j] != b'*',
        decreases text@.len() - i,
    {
        if text[i] == b'*' {
            return true;
        }
        i += 1;
    }
    false
}

/// Reads the words from `from` on up to the first mistake or the text's end
/// (CL-1 to CL-10).
fn read_words(table: &Table<'_>, text: &[u8], from: usize, mentions: &[Mention]) -> (r: Result<
    Reading,
    Mistake,
>)
    requires
        spec_apart(mentions@),
        from <= text@.len(),
    ensures
        match r {
            Ok(reading) => spec_read_on(table@, text@, mentions@, spec_reader(from as int)) == Ok::<
                ReadingModel,
                Mistake,
            >(reading@),
            Err(mistake) => spec_read_on(table@, text@, mentions@, spec_reader(from as int))
                == Err::<ReadingModel, Mistake>(mistake),
        },
{
    let mut state = State { at: from, place: 0, flags: Vec::new(), args: Vec::new(), ended: false };
    loop
        invariant
            spec_apart(mentions@),
            spec_ready(text@, mentions@, state),
            spec_read_on(table@, text@, mentions@, spec_reader(from as int)) == spec_read_on(
                table@,
                text@,
                mentions@,
                state.reader(),
            ),
        decreases text@.len() - state.at,
    {
        proof {
            lemma_cl1_every_word_moves_on(table@, text@, mentions@, state.reader());
        }
        let at = word_start(text, mentions, &mut state.place, state.at);
        if at >= text.len() {
            return Ok(Reading { flags: state.flags, args: state.args, rest: None });
        }
        match word_step(table, text, mentions, &mut state, at) {
            Step::Next => {},
            Step::Wrong(mistake) => {
                return Err(mistake);
            },
            Step::Rest => {
                return match wrong_rest(table, text, mentions, &state, at) {
                    Some(mistake) => Err(mistake),
                    None => Ok(Reading { flags: state.flags, args: state.args, rest: Some(at) }),
                };
            },
        }
    }
}

/// Reads what a command was given: the text from `from` on, which is the
/// `rest` of [`Draft::Command`](crate::composer::Draft::Command), by the
/// command's table. `text` is the whole draft and `mentions` its mention list.
///
/// - CL-1: words are parted by white space, and a mention is never parted.
/// - CL-2: `--name` is the flag with that name, or the only one whose name
///   begins so.
/// - CL-3: `-abc` is `-a -b -c`, up to the first letter whose flag takes a
///   value. A `-` alone and a `-` before a digit are no flags. No byte of a
///   mention is ever part of a flag.
/// - CL-4: a value stands behind `=`, right behind its letter, or is the next
///   word.
/// - CL-5: a value that starts with a quotation mark goes on to the same
///   mark.
/// - CL-6: an argument starts with the sign of its kind, or is `*` alone as the
///   first person. Flags stand anywhere among the arguments, until `--`, which
///   ends both, or the message or the reason.
/// - CL-7: the message or the reason starts at the first word that is neither,
///   or behind `--`, and runs to the draft's end. A command without flags and
///   arguments that takes a message reads nothing else.
/// - CL-8: a flag's value in a word of its own that looks like a flag, what
///   looks like a flag in a reason, a second value for a flag that takes one,
///   and a reason beside the flag that gives it are refused.
/// - CL-9: the first mistake is the answer, and says what is wrong and where.
/// - CL-10: each span says whether it is a mention, and none cuts a
///   character.
/// - CL-11: a `from` past the draft's end and mentions that are not the
///   draft's are refused.
/// - CL-21: what the command cannot do without and was not given is a mistake
///   where there is no other: arguments first, then the message or the reason.
/// - CL-20: no precondition and no panic.
///
/// # Errors
///
/// The first [`Mistake`], from the left, or else what is missing.
pub fn read(table: &Table<'_>, text: &[u8], from: usize, mentions: &[Mention]) -> (r: Result<
    Reading,
    Mistake,
>)
    ensures
        r matches Ok(reading) ==> spec_read(table@, text@, from as int, mentions@) == Ok::<
            ReadingModel,
            Mistake,
        >(reading@),
        r matches Err(mistake) ==> spec_read(table@, text@, from as int, mentions@) == Err::<
            ReadingModel,
            Mistake,
        >(mistake),
        // CL-11. In plain terms: which inputs are nobody's draft.
        (r matches Err(mistake) && mistake.kind is Malformed) <==> from > text@.len() || (exists|
            i: int,
        |
            0 <= i < mentions@.len() && ((#[trigger] mentions@[i]).start >= mentions@[i].end
                || mentions@[i].end > text@.len())) || (exists|i: int, j: int|
            0 <= i < j < mentions@.len() && (#[trigger] mentions@[i]).end > (
            #[trigger] mentions@[j]).start),
        // CL-21. In plain terms: a command that runs has what it needs.
        r matches Ok(reading) ==> match table.arguments {
            Arguments::None => reading.args@.len() == 0,
            Arguments::People { least, most } | Arguments::Rooms { least, most } => least
                <= reading.args@.len() && (most matches Some(most) ==> reading.args@.len() <= most),
        },
        r matches Ok(reading) ==> (reading.rest is None ==> table.follows != (Follows::Message {
            needed: true,
        })),
        // Every offset lies in the draft.
        r matches Err(mistake) ==> mistake.span.start <= mistake.span.end <= text@.len(),
        r matches Ok(reading) ==> (reading.rest matches Some(rest) ==> from <= rest < text@.len()),
        r matches Ok(reading) ==> forall|i: int|
            0 <= i < reading.args@.len() ==> from <= (#[trigger] reading.args@[i]).start
                < reading.args@[i].end <= text@.len(),
        r matches Ok(reading) ==> forall|i: int|
            0 <= i < reading.flags@.len() ==> (#[trigger] reading.flags@[i]).flag
                < table.flags@.len() && (reading.flags@[i].value matches Some(value) ==> from
                < value.start <= value.end <= text@.len()),
{
    if from > text.len() || !mentions_ok(text.len(), mentions) {
        proof {
            lemma_fits(text@.len() as int, mentions@);
        }
        return Err(
            Mistake {
                kind: MistakeKind::Malformed,
                span: Span { start: 0, end: 0, holds: Holds::Text },
            },
        );
    }
    proof {
        assert(text@.len() == text.len() && mentions@.len() == mentions.len());
        lemma_fits(text@.len() as int, mentions@);
        lemma_read_whole(table@, text@, from as int, mentions@);
    }
    let reading = match read_words(table, text, from, mentions) {
        Ok(reading) => reading,
        Err(mistake) => {
            return Err(mistake);
        },
    };
    match missing(table, &reading) {
        None => Ok(reading),
        Some(kind) => Err(
            Mistake { kind, span: Span { start: text.len(), end: text.len(), holds: Holds::Text } },
        ),
    }
}

/// Gives the bytes a flag's value or an argument stands for. `span` is one
/// that [`read`] or a [`Place`] gave for the same `text` and `mentions`.
///
/// CL-12: a quotation stands for what is between its marks, where a backslash
/// before that mark or before another backslash stands for the byte behind it;
/// anything else, a mention included, stands for itself. A span that does not
/// lie in the draft stands for no bytes, and where the mentions are not the
/// draft's, or the marks at the span's ends are not one quotation's, the bytes
/// are given as they are. CL-20: no precondition and no panic.
pub fn unquote(text: &[u8], mentions: &[Mention], span: Span) -> (r: Vec<u8>)
    ensures
        r@ == spec_unquote(text@, mentions@, span.start as int, span.end as int),
        // CL-12. What does not start with a quotation mark is as it was typed.
        span.start < span.end <= text@.len() && text@[span.start as int] != 0x22u8
            && text@[span.start as int] != 0x27u8 ==> r@ == text@.subrange(
            span.start as int,
            span.end as int,
        ),
        r@.len() <= text@.len(),
{
    if span.start > span.end || span.end > text.len() {
        return Vec::new();
    }
    proof {
        lemma_fits(text@.len() as int, mentions@);
    }
    let mut place: usize = 0;
    if span.start < span.end && mentions_ok(text.len(), mentions) && quoted(
        text,
        mentions,
        &mut place,
        span.start,
    ) {
        let mark = text[span.start];
        let mut ahead = place;
        let closed = match close(text, mentions, &mut ahead, mark, span.start + 1) {
            Some(end) => end == span.end - 1,
            None => false,
        };
        if closed {
            return unescaped(text, mentions, place, mark, span.start + 1, span.end - 1);
        }
    }
    slice_to_vec(slice_subrange(text, span.start, span.end))
}

/// What stands at the caret, where `text` ends (CL-13).
fn spot(table: &Table<'_>, text: &[u8], from: usize, mentions: &[Mention]) -> (r: Spot)
    requires
        spec_apart(mentions@),
        from <= text@.len(),
    ensures
        r@ == spec_spot_on(table@, text@, mentions@, spec_reader(from as int)),
{
    let mut state = State { at: from, place: 0, flags: Vec::new(), args: Vec::new(), ended: false };
    loop
        invariant
            spec_apart(mentions@),
            spec_ready(text@, mentions@, state),
            spec_spot_on(table@, text@, mentions@, spec_reader(from as int)) == spec_spot_on(
                table@,
                text@,
                mentions@,
                state.reader(),
            ),
        decreases text@.len() - state.at,
    {
        proof {
            lemma_cl1_every_word_moves_on(table@, text@, mentions@, state.reader());
        }
        let at = word_start(text, mentions, &mut state.place, state.at);
        if at >= text.len() {
            let argument = !state.ended && takes_more(table.arguments, state.args.len());
            let open = if state.ended {
                Vec::new()
            } else {
                open_flags(table.flags, state.flags.as_slice())
            };
            return Spot { place: Place::Between { argument }, open };
        }
        if at + 1 == text.len() && text[at] == b'-' && !state.ended && !bare_message(table)
            && !held(mentions, &mut state.place, at) {
            return Spot {
                place: Place::Flag { start: at },
                open: open_flags(table.flags, state.flags.as_slice()),
            };
        }
        let place = state.place;
        let flags = state.flags.len();
        let args = state.args.len();
        match word_step(table, text, mentions, &mut state, at) {
            Step::Rest => {
                return Spot { place: Place::Rest { start: at }, open: Vec::new() };
            },
            Step::Wrong(mistake) => {
                let given = slice_subrange(state.flags.as_slice(), 0, flags);
                return spot_wrong(table, text, mentions, place, given, at, mistake);
            },
            Step::Next => {
                if state.at >= text.len() {
                    let more = state.args.len() > args;
                    return spot_read(table, state.flags.as_slice(), flags, more, at);
                }
            },
        }
    }
}

/// Says what the word at the caret is, and which flags may still be given.
/// The arguments are those of [`read`], and `caret` is the caret's offset. The
/// name of the command itself is
/// [`completion_at`](crate::completion::completion_at)'s.
///
/// - CL-13: by the text before the caret alone. An argument, a value, a flag
///   whose value has not begun, the place between two words, and the message
///   or the reason each say where they start. Behind a mistake nothing
///   completes, but a flag's name that is still being typed, an open quotation
///   and a value still to come are no mistakes yet, and neither is anything
///   the command still needs. The flags to offer are those not given before
///   the caret's word, and those that may be given any number of times, as far
///   as they can be typed. Outside the command's text, strictly inside a
///   mention,
///   at the end of the command's name, and over mentions that are not the
///   draft's, nothing completes.
/// - CL-14: what [`read`] takes as an argument, a value, the message or the
///   reason is that at every caret in it.
/// - CL-20: no precondition and no panic.
pub fn place_at(
    table: &Table<'_>,
    text: &[u8],
    from: usize,
    mentions: &[Mention],
    caret: usize,
) -> (r: Spot)
    ensures
        r@ == spec_place_at(table@, text@, from as int, mentions@, caret as int),
        // CL-13. Where nothing completes, whatever is typed.
        caret < from || caret > text@.len() ==> r.place is Nothing,
        (exists|i: int|
            0 <= i < mentions@.len() && (#[trigger] mentions@[i]).start < caret < mentions@[i].end)
            ==> r.place is Nothing,
        // CL-13. What a place says of the bytes it names.
        r.place matches Place::Flag { start } ==> from <= start < caret <= text@.len()
            && text@[start as int] == b'-',
        r.place matches Place::Argument { start } ==> from <= start < caret <= text@.len()
            && match table.arguments {
            Arguments::None => false,
            Arguments::People { .. } => text@[start as int] == b'@' || text@[start as int] == b'*'
                && caret == start + 1,
            Arguments::Rooms { .. } => text@[start as int] == b'#' || text@[start as int] == b'!',
        },
        r.place matches Place::Value { flag, start } ==> from < start <= caret <= text@.len()
            && flag < table.flags@.len() && !(table.flags@[flag as int].takes is Nothing),
        r.place matches Place::Rest { start } ==> from <= start < caret <= text@.len() && !(
        table.follows is Nothing),
        r.place matches Place::Between { argument } ==> argument ==> !(table.arguments is None),
        // CL-13. The flags offered: each once, and only where one may stand.
        r.open@.len() > 0 ==> r.place is Flag || r.place is Between,
        forall|i: int| 0 <= i < r.open@.len() ==> (#[trigger] r.open@[i]) < table.flags@.len(),
        forall|i: int, j: int|
            0 <= i < j < r.open@.len() ==> (#[trigger] r.open@[i]) < (#[trigger] r.open@[j]),
{
    if !stands(text, from, mentions, caret) {
        return Spot { place: Place::Nothing, open: Vec::new() };
    }
    proof {
        assert(text@.len() == text.len() && mentions@.len() == mentions.len());
        assert(table@.flags.len() == table.flags.len());
        lemma_place(table@, text@.take(caret as int), from as int, mentions@);
    }
    spot(table, slice_subrange(text, 0, caret), from, mentions)
}

/// Finds the name behind white space and a slash: where a draft starts with
/// white space and then one slash that no second one follows, the bytes from
/// behind the slash up to the next white space. The shell refuses the draft
/// where that is a command's name, and else sends it.
///
/// CL-15: `None` for every other draft, a command and an escaped message
/// included. A slash with nothing behind it has an empty name. White space is
/// of any kind here, that of a Japanese keyboard and a no-break space
/// included. CL-20: no precondition and no panic.
pub fn behind_space(text: &[u8]) -> (r: Option<Name>)
    ensures
        r == spec_behind_space(text@),
        // CL-15. In plain terms, for white space of ASCII: nothing but white
        // space stands before the slash, and none in the name.
        r matches Some(name) ==> 2 <= name.start <= name.end <= text@.len() && text@[name.start - 1]
            == b'/' && (forall|i: int|
            0 <= i < name.start - 1 ==> !(0x21u8 <= #[trigger] text@[i] <= 0x7eu8)) && (forall|
            i: int,
        |
            name.start <= i < name.end ==> !spec_space(#[trigger] text@[i])),
{
    let slash = blank_end(text);
    proof {
        lemma_blank_end(text@, 0);
        if slash < text@.len() {
            lemma_next_blank(text@, slash + 1);
        }
    }
    if slash == 0 || slash >= text.len() || text[slash] != b'/' {
        return None;
    }
    if text.len() - slash > 1 && text[slash + 1] == b'/' {
        return None;
    }
    Some(Name { start: slash + 1, end: next_blank(text, slash + 1) })
}

/// Says whether two names are one slip of the hand apart. Used only to say
/// which name was probably meant.
///
/// CL-16: one byte changed, left out or added, or two unlike neighbours
/// swapped. A name is not near itself. CL-20: no precondition and no panic.
pub fn near(a: &[u8], b: &[u8]) -> (r: bool)
    ensures
        r == spec_near(a@, b@),
        // CL-16. Never the name itself, nor one longer or shorter by two.
        a@ == b@ ==> !r,
        a@.len() > b@.len() + 1 || b@.len() > a@.len() + 1 ==> !r,
{
    let mut i: usize = 0;
    while i < a.len() && i < b.len() && a[i] == b[i]
        invariant
            i <= a@.len(),
            i <= b@.len(),
            forall|k: int| 0 <= k < i ==> a@[k] == b@[k],
        decreases a@.len() - i,
    {
        i += 1;
    }
    proof {
        lemma_near_by(a@, b@, i as int);
    }
    if a.len() == b.len() {
        i < a.len() && (same_from(a, i + 1, b, i + 1) || a.len() - i > 1 && a[i] == b[i + 1] && a[i
            + 1] == b[i] && same_from(a, i + 2, b, i + 2))
    } else {
        i < b.len() && same_from(a, i, b, i + 1) || i < a.len() && same_from(a, i + 1, b, i)
    }
}

/// Says whether a pattern describes an ID, the whole of it. The body may take
/// time in the product of the two lengths, and must not try every way to
/// share the ID out among the `*`s.
///
/// CL-17: `*` stands for any run of bytes, none included, and any other byte,
/// `?` included, for itself. CL-20: no precondition and no panic.
pub fn matches_pattern(pattern: &[u8], id: &[u8]) -> (r: bool)
    ensures
        r == spec_matches(pattern@, id@),
        // CL-17. The empty pattern describes the empty ID alone.
        pattern@.len() == 0 ==> (r <==> id@.len() == 0),
{
    let mut p: usize = 0;
    let mut i: usize = 0;
    // Behind the last `*` so far, and where its run of bytes ends now.
    let mut star: Option<usize> = None;
    let mut run: usize = 0;
    proof {
        assert(pattern@.skip(0) =~= pattern@);
        assert(id@.skip(0) =~= id@);
    }
    while i < id.len()
        invariant
            spec_trying(pattern@, id@, star, p as int, run as int, i as int),
        decreases id@.len() - run, pattern@.len() - p, id@.len() - i,
    {
        if p < pattern.len() && pattern[p] == b'*' {
            proof {
                lemma_next_star(pattern@, id@, star, p as int, run as int, i as int);
            }
            p += 1;
            star = Some(p);
            run = i;
        } else if p < pattern.len() && pattern[p] == id[i] {
            proof {
                lemma_next_byte(pattern@, id@, star, p as int, run as int, i as int);
            }
            p += 1;
            i += 1;
        } else {
            proof {
                lemma_next_run(pattern@, id@, star, p as int, run as int, i as int);
            }
            let Some(behind) = star else {
                return false;
            };
            p = behind;
            run += 1;
            i = run;
        }
    }
    proof {
        lemma_run_ends(pattern@, id@, star, p as int, run as int);
    }
    while p < pattern.len()
        invariant
            p <= pattern@.len(),
            spec_matches(pattern@, id@) == spec_matches(pattern@.skip(p as int), Seq::empty()),
        decreases pattern@.len() - p,
    {
        proof {
            assert(pattern@.skip(p as int).drop_first() =~= pattern@.skip(p + 1));
        }
        if pattern[p] != b'*' {
            return false;
        }
        p += 1;
    }
    true
}

/// Says whether a pattern would match every user ID, however it is written:
/// `*`, `**`, `@*`, `@*:*`, `*:*` and so on. Such a pattern names everybody and
/// is taken (D466); the words of the question say so.
///
/// CL-18: it does exactly where it matches the two IDs `@x:y` and `@z:w`,
/// which share nothing but the two signs. CL-20: no precondition and no panic.
pub fn names_everybody(pattern: &[u8]) -> (r: bool)
    ensures
        r == spec_names_everybody(pattern@),
        // CL-18. In two IDs.
        r <==> spec_matches(pattern@, seq![b'@', b'x', b':', b'y']) && spec_matches(
            pattern@,
            seq![b'@', b'z', b':', b'w'],
        ),
{
    let one = [b'@', b'x', b':', b'y'];
    let other = [b'@', b'z', b':', b'w'];
    proof {
        lemma_everybody(pattern@);
    }
    matches_pattern(pattern, one.as_slice()) && matches_pattern(pattern, other.as_slice())
}

/// Says what an argument names, or the value of a flag that names a person or a
/// room. The shell asks only for a span that holds no mention; one that is a
/// mention names what the mention does.
///
/// CL-22: a word that starts with `@` and holds a `*` is a pattern, also where
/// it would be an old user ID, and so is exactly `*`, which stands for everybody
/// (D466), though several `*` are none; a whole user ID is one that
/// [`UserId::parse`](crate::ids::UserId::parse) takes; a whole room is one that
/// [`RoomAlias::parse`](crate::ids::RoomAlias::parse) or
/// [`RoomId::parse`](crate::ids::RoomId::parse) takes; and anything else is a
/// bare name, which the shell refuses. CL-20: no precondition and no panic.
pub fn target(word: &str) -> (r: Target)
    ensures
        r == spec_target(encode_utf8(word@)),
        // CL-22. In plain terms.
        r is Pattern <==> {
            ||| encode_utf8(word@).len() > 0 && encode_utf8(word@)[0] == b'@' && (exists|i: int|
                0 <= i < encode_utf8(word@).len() && #[trigger] encode_utf8(word@)[i] == b'*')
            ||| encode_utf8(word@) == seq![b'*']
        },
        r is User ==> user_id_acceptable(encode_utf8(word@)),
        r is Room <==> room_alias_ok(encode_utf8(word@)) || room_id_ok(encode_utf8(word@)),
        r is Bare ==> !user_id_acceptable(encode_utf8(word@)),
{
    let bytes = word.as_bytes();
    if !bytes.is_empty() && bytes[0] == b'@' && holds_star(bytes) || bytes.len() == 1 && bytes[0]
        == b'*' {
        Target::Pattern
    } else if UserId::parse(word).is_ok() {
        Target::User
    } else if RoomAlias::parse(word).is_ok() || RoomId::parse(word).is_ok() {
        Target::Room
    } else {
        Target::Bare
    }
}

/// CL-1. Every word moves the reader on, and never past the text's end: the
/// branches of [`spec_read_on`] and [`spec_spot_on`] for a reader that stands
/// still are never taken.
pub proof fn lemma_cl1_every_word_moves_on(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
)
    requires
        0 <= reader.at <= text.len(),
    ensures
        ({
            let at = spec_word_start(text, mentions, reader.at);
            &&& reader.at <= at <= text.len()
            &&& at < text.len() ==> (spec_word(
                table,
                text,
                mentions,
                reader,
                at,
            ) matches WordStep::Next(next) ==> at < next.at <= text.len())
        }),
{
    let at = spec_word_start(text, mentions, reader.at);
    lemma_word_start(text, mentions, reader.at);
    if at < text.len() && spec_word(table, text, mentions, reader, at) is Next {
        lemma_word_next(table, text, mentions, reader, at);
    }
}

/// CL-1, CL-6 and CL-10. The arguments in plain terms, without the reader:
/// each starts with the sign its kind asks for, or is `*` alone and the first
/// person; stands from the text's start or from behind white space up to white
/// space or the draft's end; and holds white space only in a mention. They are
/// apart and in the draft's order, no more than the table allows, and before
/// the message or the reason.
pub proof fn lemma_cl6_the_arguments_in_plain_terms(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
)
    requires
        text.len() <= usize::MAX,
    ensures
        spec_read(table, text, from, mentions) matches Ok(reading) ==> {
            &&& forall|i: int|
                0 <= i < reading.args.len() ==> {
                    let arg = #[trigger] reading.args[i];
                    &&& from <= arg.start < arg.end <= text.len()
                    &&& match table.arguments {
                        Arguments::None => false,
                        Arguments::People { most, .. } => (text[arg.start as int] == b'@' || i == 0
                            && arg.end == arg.start + 1 && text[arg.start as int] == b'*'
                            && !spec_covered(mentions, arg.start as int)) && (most matches Some(
                            most,
                        ) ==> reading.args.len() <= most),
                        Arguments::Rooms { most, .. } => (text[arg.start as int] == b'#'
                            || text[arg.start as int] == b'!') && (most matches Some(most)
                            ==> reading.args.len() <= most),
                    }
                    &&& arg.start == from || spec_space(text[arg.start - 1])
                    &&& arg.end == text.len() || spec_space(text[arg.end as int])
                    &&& reading.rest matches Some(rest) ==> arg.end < rest
                }
            &&& forall|i: int, at: int|
                0 <= i < reading.args.len() && (#[trigger] reading.args[i]).start <= at
                    < reading.args[i].end && spec_space(#[trigger] text[at]) ==> spec_covered(
                    mentions,
                    at,
                )
            &&& forall|i: int, j: int|
                0 <= i < j < reading.args.len() ==> (#[trigger] reading.args[i]).end < (
                #[trigger] reading.args[j]).start
        },
{
    if 0 <= from <= text.len() && spec_fits(text.len() as int, mentions) {
        lemma_args_read(table, text, from, mentions, spec_reader(from));
        if let Ok(reading) = spec_read_on(table, text, mentions, spec_reader(from)) {
            assert forall|i: int| 0 <= i < reading.args.len() implies (
            #[trigger] reading.args[i]).end == text.len() || spec_break(
                text,
                mentions,
                reading.args[i].end as int,
            ) by {
                lemma_word_end(text, mentions, reading.args[i].start as int);
            }
            assert forall|i: int, at: int|
                0 <= i < reading.args.len() && (#[trigger] reading.args[i]).start <= at
                    < reading.args[i].end && spec_space(#[trigger] text[at]) implies spec_covered(
                mentions,
                at,
            ) by {
                lemma_word_end(text, mentions, reading.args[i].start as int);
                assert(!spec_break(text, mentions, at));
            }
        }
    }
}

/// CL-4 and CL-8. The flags in plain terms: each is one of the table's, has a
/// value exactly where it takes one, and its value ends the word. A value that
/// starts with `-` or looks like a flag stands right behind its flag, never in
/// a word of its own, and what looks like a flag behind white space that parts
/// no words is in a value only within quotation marks. A flag that takes one
/// value is given once, and the flag that gives the reason never beside one.
pub proof fn lemma_cl8_the_flags_in_plain_terms(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
)
    requires
        text.len() <= usize::MAX,
        table.flags.len() <= usize::MAX,
    ensures
        spec_read(table, text, from, mentions) matches Ok(reading) ==> {
            &&& forall|i: int|
                0 <= i < reading.flags.len() ==> {
                    let given = #[trigger] reading.flags[i];
                    &&& given.flag < table.flags.len()
                    &&& given.value is None <==> table.flags[given.flag as int].takes is Nothing
                    &&& given.value matches Some(value) ==> {
                        &&& from + 2 <= value.start <= value.end <= text.len()
                        &&& value.end == text.len() || spec_space(text[value.end as int])
                        &&& value.start < value.end && !spec_covered(mentions, value.start as int)
                            && (text[value.start as int] == b'-' || spec_looks(
                            text,
                            mentions,
                            value.start as int,
                        )) ==> !spec_space(text[value.start - 1])
                        &&& forall|at: int|
                            value.start < at < value.end && spec_behind_wide(text, at)
                                && #[trigger] spec_looks(text, mentions, at) ==> spec_quoted(
                                text,
                                mentions,
                                value.start as int,
                            )
                        &&& reading.rest matches Some(rest) ==> value.end < rest
                    }
                }
            &&& forall|i: int, j: int|
                0 <= i < j < reading.flags.len() && (#[trigger] reading.flags[i]).flag == (
                #[trigger] reading.flags[j]).flag ==> !(
                table.flags[reading.flags[i].flag as int].takes is One)
            &&& forall|i: int|
                0 <= i < reading.flags.len() && reading.rest is Some && (
                table.follows matches Follows::Reason { flag: Some(flag), .. } && flag == (
                #[trigger] reading.flags[i]).flag) ==> false
        },
{
    if 0 <= from <= text.len() && spec_fits(text.len() as int, mentions) {
        lemma_fits_apart(text.len() as int, mentions);
        lemma_sound_read(table, text, from, mentions, spec_reader(from));
        if let Ok(reading) = spec_read_on(table, text, mentions, spec_reader(from)) {
            assert forall|i: int| 0 <= i < reading.flags.len() implies ((
            #[trigger] reading.flags[i]).value matches Some(value) ==> {
                &&& value.end == text.len() || spec_break(text, mentions, value.end as int)
                &&& forall|at: int|
                    value.start < at < value.end && spec_behind_wide(text, at)
                        && #[trigger] spec_looks(text, mentions, at) ==> spec_quoted(
                        text,
                        mentions,
                        value.start as int,
                    )
            }) by {
                if let Some(value) = reading.flags[i].value {
                    lemma_plain_value(text, mentions, value.start as int);
                }
            }
            if let Some(flag) = spec_reason_flag(table.follows) {
                lemma_was_given(reading.flags, flag as int);
            }
        }
    }
}

/// CL-7. The message or the reason in plain terms: a command that takes nothing
/// more has none, and any other's starts a word, at its first byte.
pub proof fn lemma_cl7_the_rest_in_plain_terms(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
)
    requires
        text.len() <= usize::MAX,
    ensures
        spec_read(table, text, from, mentions) matches Ok(reading) ==> (reading.rest matches Some(
            rest,
        ) ==> {
            &&& !(table.follows is Nothing)
            &&& from <= rest < text.len()
            &&& rest == from || spec_space(text[rest - 1])
            &&& !spec_space(text[rest as int]) || spec_covered(mentions, rest as int)
        }),
{
    if 0 <= from <= text.len() && spec_fits(text.len() as int, mentions) {
        lemma_args_read(table, text, from, mentions, spec_reader(from));
    }
}

/// CL-2. Whether the long name of the flag at `i` starts with the bytes of
/// `name`, one by one, and is a name that can be typed.
pub open spec fn spec_letters_begin(flags: Seq<FlagModel>, name: Seq<u8>, i: int) -> bool {
    &&& 0 <= i < flags.len() && name.len() <= flags[i].long.len()
    &&& forall|k: int| 0 <= k < name.len() ==> flags[i].long[k] == #[trigger] name[k]
    &&& flags[i].long.len() > 0 && flags[i].long[0] != b'-'
    &&& forall|k: int|
        0 <= k < flags[i].long.len() ==> (#[trigger] flags[i].long[k]) != b'=' && !spec_space(
            flags[i].long[k],
        )
}

/// CL-2. What a long name finds, letter by letter: a flag whose name begins
/// so, and where that is not its whole name, the only such flag; none exactly
/// when no flag's name begins so, or nothing is typed; and more than one only
/// where none is written whole.
pub proof fn lemma_cl2_what_a_long_name_finds(flags: Seq<FlagModel>, name: Seq<u8>)
    ensures
        match spec_find_long(flags, name) {
            Found::Flag(found) => {
                &&& name.len() > 0
                &&& spec_letters_begin(flags, name, found)
                &&& flags[found].long.len() == name.len() || forall|i: int| #[trigger]
                    spec_letters_begin(flags, name, i) ==> i == found
                &&& forall|i: int| #[trigger]
                    spec_letters_begin(flags, name, i) && flags[i].long.len() == name.len()
                        ==> found <= i && flags[found].long.len() == name.len()
            },
            Found::Unknown => name.len() == 0 || forall|i: int|
                !#[trigger] spec_letters_begin(flags, name, i),
            Found::Ambiguous => {
                &&& name.len() > 0
                &&& forall|i: int| #[trigger]
                    spec_letters_begin(flags, name, i) ==> flags[i].long.len() > name.len()
                &&& exists|i: int, j: int|
                    i < j && #[trigger] spec_letters_begin(flags, name, i)
                        && #[trigger] spec_letters_begin(flags, name, j)
            },
        },
{
    lemma_named(flags, name, 0);
    lemma_begun(flags, name, 0);
    if let Some(first) = spec_begun(flags, name, 0) {
        lemma_begun(flags, name, first + 1);
    }
    assert forall|i: int| 0 <= i < flags.len() implies (#[trigger] spec_letters_begin(
        flags,
        name,
        i,
    ) <==> spec_begins(flags[i], name)) by {
        lemma_letters_begin(flags, name, i);
    }
    assert forall|i: int| #[trigger]
        spec_letters_begin(flags, name, i) && flags[i].long.len()
            == name.len() implies flags[i].long == name && spec_typable(name) by {}
    assert(name.subrange(0, name.len() as int) =~= name);
    match spec_find_long(flags, name) {
        Found::Flag(found) => {},
        Found::Ambiguous => {
            let first = spec_begun(flags, name, 0)->0;
            let second = spec_begun(flags, name, first + 1)->0;
            assert(spec_letters_begin(flags, name, first));
            assert(spec_letters_begin(flags, name, second));
        },
        Found::Unknown => {},
    }
}

/// CL-21. The table that needs nothing and is else the same.
pub open spec fn spec_needing_nothing(table: TableModel) -> TableModel {
    TableModel {
        flags: table.flags,
        arguments: match table.arguments {
            Arguments::None => Arguments::None,
            Arguments::People { most, .. } => Arguments::People { least: 0, most },
            Arguments::Rooms { most, .. } => Arguments::Rooms { least: 0, most },
        },
        follows: match table.follows {
            Follows::Nothing => Follows::Nothing,
            Follows::Message { .. } => Follows::Message { needed: false },
            Follows::Reason { flag, .. } => Follows::Reason { needed: false, flag },
        },
    }
}

/// CL-21. What a command needs changes one thing alone: a command that would
/// run without it does not run where it is not there. Every other mistake comes
/// before it, and nothing that completes depends on it.
pub proof fn lemma_cl21_what_is_missing_counts_last(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    caret: int,
)
    requires
        text.len() <= usize::MAX,
    ensures
        ({
            let read = spec_read(table, text, from, mentions);
            let end = text.len() as usize;
            match spec_read(spec_needing_nothing(table), text, from, mentions) {
                Err(mistake) => read == Err::<ReadingModel, Mistake>(mistake) && !(
                mistake.kind is MissingArguments || mistake.kind is MissingMessage
                    || mistake.kind is MissingReason),
                Ok(reading) => {
                    let few = match table.arguments {
                        Arguments::None => false,
                        Arguments::People { least, .. } => reading.args.len() < least,
                        Arguments::Rooms { least, .. } => reading.args.len() < least,
                    };
                    let silent = reading.rest is None && match table.follows {
                        Follows::Reason { flag: Some(flag), .. } => forall|i: int|
                            0 <= i < reading.flags.len() ==> (#[trigger] reading.flags[i]).flag
                                != flag,
                        _ => true,
                    };
                    let message = table.follows == (Follows::Message { needed: true });
                    let reason = table.follows matches Follows::Reason { needed: true, .. };
                    &&& few ==> read == spec_slip(MistakeKind::MissingArguments, end, end)
                    &&& !few && silent && message ==> read == spec_slip(
                        MistakeKind::MissingMessage,
                        end,
                        end,
                    )
                    &&& !few && silent && reason ==> read == spec_slip(
                        MistakeKind::MissingReason,
                        end,
                        end,
                    )
                    &&& !few && !(silent && (message || reason)) ==> read == Ok::<
                        ReadingModel,
                        Mistake,
                    >(reading)
                },
            }
        }),
        spec_place_at(table, text, from, mentions, caret) == spec_place_at(
            spec_needing_nothing(table),
            text,
            from,
            mentions,
            caret,
        ),
{
    lemma_needs_count_last(table, text, from, mentions);
    lemma_needs_count_last(table, text.take(caret), from, mentions);
    if 0 <= from <= text.len() && spec_fits(text.len() as int, mentions) {
        lemma_fits_apart(text.len() as int, mentions);
        lemma_read_whole(table, text, from, mentions);
        if let Ok(reading) = spec_read_on(table, text, mentions, spec_reader(from)) {
            if let Some(flag) = spec_reason_flag(table.follows) {
                lemma_was_given(reading.flags, flag as int);
            }
        }
    }
}

/// CL-3. Letters together are the letters apart: for two flags that take
/// nothing, `-ab` and `-a -b` give both, in that order.
pub proof fn lemma_cl3_letters_together_are_letters_apart(
    table: TableModel,
    a: u8,
    b: u8,
    one: int,
    two: int,
)
    requires
        table.flags.len() <= usize::MAX,
        spec_needing_nothing(table) == table,
        spec_find_short(table.flags, a, 0) == Some(one),
        spec_find_short(table.flags, b, 0) == Some(two),
        table.flags[one].takes is Nothing,
        table.flags[two].takes is Nothing,
    ensures
        spec_read(table, seq![b'-', a, b], 0, Seq::empty()) == spec_got(
            seq![spec_bare(one as usize), spec_bare(two as usize)],
            Seq::empty(),
            None,
        ),
        spec_read(table, seq![b'-', a, b' ', b'-', b], 0, Seq::empty()) == spec_got(
            seq![spec_bare(one as usize), spec_bare(two as usize)],
            Seq::empty(),
            None,
        ),
{
    lemma_letters(table, a, b, one, two);
}

/// CL-4. The four ways to give a value say the same: for a flag with the name
/// `name` and the letter `letter`, and a value of ASCII that one word holds and
/// that starts with neither a dash nor a quotation mark, `--name=value`, `--name value`,
/// `-lvalue` and `-l value` each give the flag the value's bytes, and nothing
/// else.
pub proof fn lemma_cl4_four_ways_to_give_a_value(
    table: TableModel,
    flag: int,
    name: Seq<u8>,
    letter: u8,
    value: Seq<u8>,
)
    requires
        name.len() + value.len() + 3 <= usize::MAX,
        table.flags.len() <= usize::MAX,
        spec_needing_nothing(table) == table,
        spec_find_long(table.flags, name) == Found::Flag(flag),
        spec_find_short(table.flags, letter, 0) == Some(flag),
        !(table.flags[flag].takes is Nothing),
        forall|i: int| 0 <= i < name.len() ==> !spec_space(#[trigger] name[i]) && name[i] != b'=',
        value.len() > 0,
        forall|i: int| 0 <= i < value.len() ==> 0x21u8 <= (#[trigger] value[i]) <= 0x7eu8,
        value[0] != b'-' && value[0] != b'"' && value[0] != b'\'',
    ensures
        forall|text: Seq<u8>|
            text == seq![b'-', b'-'] + name + seq![b'='] + value || text == seq![b'-', b'-'] + name
                + seq![b' '] + value || text == seq![b'-', letter] + value || text == seq![
                b'-',
                letter,
                b' ',
            ] + value ==> #[trigger] spec_read(table, text, 0, Seq::empty()) == spec_got(
                seq![
                    spec_valued(
                        flag as usize,
                        (text.len() - value.len()) as usize,
                        text.len() as usize,
                    ),
                ],
                Seq::empty(),
                None,
            ),
{
    assert forall|text: Seq<u8>|
        text == seq![b'-', b'-'] + name + seq![b'='] + value || text == seq![b'-', b'-'] + name
            + seq![b' '] + value || text == seq![b'-', letter] + value || text == seq![
            b'-',
            letter,
            b' ',
        ] + value implies #[trigger] spec_read(table, text, 0, Seq::empty()) == spec_got(
        seq![spec_valued(flag as usize, (text.len() - value.len()) as usize, text.len() as usize)],
        Seq::empty(),
        None,
    ) by {
        lemma_each_way(table, flag, name, letter, value, text);
    }
}

/// CL-5 and CL-12. `bytes` in quotation marks: `mark`, the bytes with a
/// backslash before each `mark` and each backslash, and `mark`.
pub open spec fn spec_in_marks(bytes: Seq<u8>, mark: u8) -> Seq<u8> {
    seq![mark] + spec_escaped(bytes, mark) + seq![mark]
}

/// CL-5 and CL-12. `bytes` with a backslash before each `mark` and each
/// backslash.
pub open spec fn spec_escaped(bytes: Seq<u8>, mark: u8) -> Seq<u8>
    decreases bytes.len(),
{
    if bytes.len() == 0 {
        Seq::empty()
    } else if bytes[0] == mark || bytes[0] == b'\\' {
        seq![b'\\', bytes[0]] + spec_escaped(bytes.drop_first(), mark)
    } else {
        seq![bytes[0]] + spec_escaped(bytes.drop_first(), mark)
    }
}

/// CL-5 and CL-12. Any text can be a value: put in quotation marks, behind `=`
/// or as a word of its own, it is read whole, and stands for itself again,
/// whatever dashes, marks, backslashes and white space it holds.
pub proof fn lemma_cl12_any_text_can_be_a_value(
    table: TableModel,
    flag: int,
    name: Seq<u8>,
    joint: u8,
    bytes: Seq<u8>,
    mark: u8,
)
    requires
        mark == b'"' || mark == b'\'',
        joint == b'=' || joint == b' ',
        name.len() + spec_in_marks(bytes, mark).len() + 3 <= usize::MAX,
        table.flags.len() <= usize::MAX,
        spec_needing_nothing(table) == table,
        spec_find_long(table.flags, name) == Found::Flag(flag),
        !(table.flags[flag].takes is Nothing),
        forall|i: int| 0 <= i < name.len() ==> !spec_space(#[trigger] name[i]) && name[i] != b'=',
    ensures
        ({
            let text = seq![b'-', b'-'] + name + seq![joint] + spec_in_marks(bytes, mark);
            let start = (name.len() + 3) as int;
            &&& spec_read(table, text, 0, Seq::empty()) == spec_got(
                seq![spec_valued(flag as usize, start as usize, text.len() as usize)],
                Seq::empty(),
                None,
            )
            &&& spec_unquote(text, Seq::empty(), start, text.len() as int) == bytes
        }),
{
    lemma_any_text(table, flag, name, joint, bytes, mark);
}

/// CL-8. No flag is lost: where a word of a command that takes no message
/// starts with `--` or with `-` and a letter, and the text has no quotation
/// mark and no `--` alone up to there, the command is refused or the flag was
/// given. So `--dry-run` is never part of a reason, of another flag's value or
/// of nothing at all.
pub proof fn lemma_cl8_no_flag_is_lost(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    at: int,
)
    requires
        text.len() <= usize::MAX,
        table.flags.len() <= usize::MAX,
        !(table.follows is Message),
        0 <= from <= at,
        at + 1 < text.len(),
        text[at] == b'-' && !spec_covered(mentions, at),
        text[at + 1] == b'-' || spec_letter(text[at + 1]),
        at == from || spec_break(text, mentions, at - 1),
        forall|i: int| from <= i < text.len() ==> (#[trigger] text[i]) != b'"' && text[i] != b'\'',
        forall|i: int|
            from <= i <= at && (i == from || spec_space(text[i - 1])) && (#[trigger] text[i])
                == b'-' && text[i + 1] == b'-' ==> i + 2 < text.len() && !spec_space(text[i + 2]),
    ensures
        spec_read(table, text, from, mentions) matches Ok(reading) ==> exists|i: int|
            0 <= i < reading.flags.len() && if text[at + 1] == b'-' {
                spec_find_long(
                    table.flags,
                    text.subrange(at + 2, spec_name_end(text, mentions, at + 2)),
                ) == Found::Flag((#[trigger] reading.flags[i]).flag as int)
            } else {
                spec_find_short(table.flags, text[at + 1], 0) == Some(reading.flags[i].flag as int)
            },
{
    let start = spec_reader(from);
    lemma_flag_not_lost(table, text, from, mentions, start, at);
    if let Ok(reading) = spec_read_on(table, text, mentions, start) {
        let i = choose|i: int|
            0 <= i < reading.flags.len() && spec_gives(
                table,
                text,
                mentions,
                at,
                #[trigger] reading.flags[i],
            );
    }
}

/// CL-8. No longer dash and no other white space is a way around: where a word
/// of such a command starts with a dash made longer that looks like a flag, or
/// where anything that looks like one stands right behind white space that
/// parts no words, the command is refused, or it stands inside an argument that
/// is no mention, whose text [`target`] looks at.
///
/// This holds for a table whose own long names have no such white space
/// ([`spec_plain_names`]); D461 names no flag with any. With a flag named `a`,
/// a vertical tab, `-n`, the text `--` and that name gives this flag, though
/// `-n` stands right behind the vertical tab.
pub proof fn lemma_cl8_no_other_dash_or_space_hides_a_flag(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    at: int,
)
    requires
        text.len() <= usize::MAX,
        table.flags.len() <= usize::MAX,
        !(table.follows is Message),
        spec_plain_names(table),
        0 <= from <= at < text.len(),
        spec_looks(text, mentions, at),
        at > from && spec_behind_wide(text, at) || spec_long_dash(text, at) && (at == from
            || spec_break(text, mentions, at - 1)),
        forall|i: int| from <= i < text.len() ==> (#[trigger] text[i]) != b'"' && text[i] != b'\'',
        forall|i: int|
            from <= i <= at && (i == from || spec_space(text[i - 1])) && (#[trigger] text[i])
                == b'-' && text[i + 1] == b'-' ==> i + 2 < text.len() && !spec_space(text[i + 2]),
    ensures
        spec_read(table, text, from, mentions) matches Ok(reading) ==> exists|i: int|
            0 <= i < reading.args.len() && (#[trigger] reading.args[i]).start < at
                < reading.args[i].end && !(reading.args[i].holds is Mention),
{
    if spec_fits(text.len() as int, mentions) {
        lemma_fits_apart(text.len() as int, mentions);
        lemma_reader(table, text, from, mentions);
        lemma_nothing_hides(table, text, from, mentions, spec_reader(from), at);
    }
}

/// CL-6 and CL-7. `--` ends the flags and the arguments. Put behind a command
/// that is read without a mistake and has neither a `--` nor a message or a
/// reason yet, it starts one at the next byte that is not white space, whatever
/// stands there; and where nothing may follow, what stands there is a mistake.
pub proof fn lemma_cl6_two_dashes_end_flags_and_arguments(
    table: TableModel,
    text: Seq<u8>,
    behind: Seq<u8>,
)
    requires
        text.len() + behind.len() + 4 <= usize::MAX,
        spec_needing_nothing(table) == table,
        !spec_bare_message(table),
        behind.len() > 0 && !spec_space(behind[0]),
        spec_read(table, text, 0, Seq::empty()) matches Ok(reading) && reading.rest is None,
        forall|i: int|
            0 <= i && i + 1 < text.len() && (i == 0 || spec_space(text[i - 1])) && (
            #[trigger] text[i]) == b'-' && text[i + 1] == b'-' ==> i + 2 < text.len()
                && !spec_space(text[i + 2]),
    ensures
        ({
            let whole = text + seq![b' ', b'-', b'-', b' '] + behind;
            let start = (text.len() + 4) as usize;
            let given = spec_read(table, text, 0, Seq::empty())->Ok_0;
            let said = spec_read(table, whole, 0, Seq::empty());
            &&& table.follows is Nothing ==> (said matches Err(mistake) && mistake.kind is NoPlace
                && mistake.span.start == start)
            &&& !(table.follows is Nothing) && !spec_reason_given(table.follows, given.flags)
                ==> said == Ok::<ReadingModel, Mistake>(ReadingModel { rest: Some(start), ..given })
            &&& spec_reason_given(table.follows, given.flags) ==> (said matches Err(mistake)
                && mistake.kind is ReasonTwice && mistake.span.start == start)
        }),
{
    lemma_dashes_end(table, text, behind);
}

/// CL-7. A command with neither flags nor arguments that takes a message reads
/// none: its message starts at the first byte that is not white space, whatever
/// stands there.
pub proof fn lemma_cl7_a_message_alone_is_taken_as_it_is(
    needed: bool,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    start: int,
)
    requires
        text.len() <= usize::MAX,
        spec_fits(text.len() as int, mentions),
        0 <= from <= start < text.len(),
        forall|i: int| from <= i < start ==> #[trigger] spec_break(text, mentions, i),
        !spec_break(text, mentions, start),
    ensures
        spec_read(
            TableModel {
                flags: Seq::empty(),
                arguments: Arguments::None,
                follows: Follows::Message { needed },
            },
            text,
            from,
            mentions,
        ) == spec_got(Seq::empty(), Seq::empty(), Some(start as usize)),
{
    let table = TableModel {
        flags: Seq::empty(),
        arguments: Arguments::None,
        follows: Follows::Message { needed },
    };
    lemma_word_start_is(text, mentions, from, start);
}

/// CL-9. Each mistake in plain terms: what is true of the draft where it is
/// reported.
pub proof fn lemma_cl9_what_a_mistake_says(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
)
    requires
        0 <= from <= text.len() <= usize::MAX,
        table.flags.len() <= usize::MAX,
        spec_fits(text.len() as int, mentions),
    ensures
        spec_read(table, text, from, mentions) matches Err(mistake) ==> {
            let start = mistake.span.start as int;
            let end = mistake.span.end as int;
            let takes = |flag: usize| table.flags[flag as int].takes;
            let missing = mistake.kind is MissingArguments || mistake.kind is MissingMessage
                || mistake.kind is MissingReason;
            &&& from <= start <= end <= text.len()
            &&& start == end <==> missing
            &&& match mistake.kind {
                // No long name begins so, or no flag has the letter; or a
                // mention stands there.
                MistakeKind::UnknownFlag => !(mistake.span.holds is Text) || if text[start] == b'-'
                    && end >= start + 2 && text[start + 1] == b'-' {
                    end == start + 2 || forall|i: int|
                        0 <= i < table.flags.len() ==> !spec_begins(
                            #[trigger] table.flags[i],
                            text.subrange(start + 2, end),
                        )
                } else {
                    !spec_letter(text[start]) || forall|i: int|
                        0 <= i < table.flags.len() ==> (#[trigger] table.flags[i]).short != Some(
                            text[start],
                        )
                },
                MistakeKind::AmbiguousFlag => mistake.span.holds is Text && text[start] == b'-'
                    && text[start + 1] == b'-' && exists|i: int, j: int|
                    0 <= i < j < table.flags.len() && spec_begins(
                        #[trigger] table.flags[i],
                        text.subrange(start + 2, end),
                    ) && spec_begins(#[trigger] table.flags[j], text.subrange(start + 2, end)),
                // Nothing but white space follows.
                MistakeKind::MissingValue { flag } => flag < table.flags.len() && !(takes(
                    flag,
                ) is Nothing) && forall|i: int|
                    end <= i < text.len() ==> spec_space(#[trigger] text[i]),
                MistakeKind::UnwantedValue { flag } => flag < table.flags.len() && takes(
                    flag,
                ) is Nothing && end < text.len() && text[end] == b'=',
                MistakeKind::RepeatedFlag { flag } => flag < table.flags.len() && takes(
                    flag,
                ) is One,
                MistakeKind::DashValue { flag } => flag < table.flags.len() && !(takes(
                    flag,
                ) is Nothing) && !spec_covered(mentions, start) && (text[start] == b'-'
                    || spec_looks(text, mentions, start)) && (spec_space(text[start - 1])
                    || spec_behind_wide(text, start)),
                // Every such mark that follows is escaped or a mention's.
                MistakeKind::UnclosedQuote { flag } => flag < table.flags.len() && !(takes(
                    flag,
                ) is Nothing) && (text[start] == b'"' || text[start] == b'\'') && end == text.len()
                    && forall|i: int|
                    start < i < end && (#[trigger] text[i]) == text[start] && !spec_covered(
                        mentions,
                        i,
                    ) ==> text[i - 1] == b'\\',
                MistakeKind::TextBehindQuote { flag } => flag < table.flags.len() && !(takes(
                    flag,
                ) is Nothing) && (text[start - 1] == b'"' || text[start - 1] == b'\''),
                MistakeKind::FlagInReason => table.follows is Reason && spec_looks(
                    text,
                    mentions,
                    start,
                ) && (start == from || spec_space(text[start - 1]) || spec_behind_wide(
                    text,
                    start,
                )),
                MistakeKind::ReasonTwice { flag } => flag < table.flags.len() && (
                table.follows matches Follows::Reason { flag: Some(named), .. } && named == flag)
                    && start > from && spec_space(text[start - 1]) && end == text.len(),
                MistakeKind::TooMany => match table.arguments {
                    Arguments::None => false,
                    Arguments::People { most, .. } => most is Some && text[start] == b'@',
                    Arguments::Rooms { most, .. } => most is Some && (text[start] == b'#'
                        || text[start] == b'!'),
                },
                MistakeKind::NoPlace => table.follows is Nothing && (start == from || spec_space(
                    text[start - 1],
                )),
                MistakeKind::MissingArguments => !(table.arguments is None) && start == text.len(),
                MistakeKind::MissingMessage => table.follows == (Follows::Message { needed: true })
                    && start == text.len(),
                MistakeKind::MissingReason => table.follows is Reason && start == text.len(),
                MistakeKind::Malformed => false,
            }
        },
{
    lemma_fits_apart(text.len() as int, mentions);
    lemma_read_whole(table, text, from, mentions);
}

/// CL-10. What a span holds of a mention list, in plain terms: exactly the
/// mention with its bounds, no byte of any, or something else.
pub proof fn lemma_cl10_what_a_span_holds(len: int, mentions: Seq<Mention>, start: int, end: int)
    requires
        spec_fits(len, mentions),
        0 <= start <= end <= len <= usize::MAX,
        mentions.len() <= usize::MAX,
    ensures
        ({
            let span = spec_span(mentions, start, end);
            &&& span.start == start && span.end == end
            &&& forall|i: int|
                0 <= i < mentions.len() ==> (span.holds == Holds::Mention(i as usize) <==> (
                #[trigger] mentions[i]).start == start && mentions[i].end == end)
            &&& span.holds matches Holds::Mention(i) ==> i < mentions.len()
            &&& span.holds is Text <==> forall|i: int|
                0 <= i < mentions.len() ==> (#[trigger] mentions[i]).end <= start || end
                    <= mentions[i].start
        }),
{
    lemma_holds_plain(mentions, start, end, mentions.len() as int);
    assert forall|i: int|
        0 <= i < mentions.len() && (#[trigger] mentions[i]).start == start && mentions[i].end
            == end implies spec_span(mentions, start, end).holds == Holds::Mention(i as usize) by {
        lemma_holds(mentions, i, start, end, mentions.len() as int);
    }
}

/// CL-10. Whether a character of a UTF-8 text may start at `at`: the byte there
/// does not carry one on, or the text ends there.
pub open spec fn spec_boundary(text: Seq<u8>, at: int) -> bool {
    at >= text.len() || !(0x80u8 <= text[at] < 0xc0u8)
}

/// CL-10. No span cuts a character. In a text where, as in every UTF-8 text, a
/// character starts behind each byte of ASCII, and where `from` and the
/// mentions stand at characters, every offset of the answer does.
pub proof fn lemma_cl10_no_character_is_cut(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
)
    requires
        0 <= from <= text.len() <= usize::MAX,
        spec_boundary(text, from),
        forall|i: int|
            0 <= i < text.len() && (#[trigger] text[i]) < 0x80u8 ==> spec_boundary(text, i + 1),
        forall|i: int|
            0 <= i < mentions.len() ==> spec_boundary(text, (#[trigger] mentions[i]).start as int)
                && spec_boundary(text, mentions[i].end as int),
    ensures
        match spec_read(table, text, from, mentions) {
            Ok(reading) => {
                &&& forall|i: int|
                    0 <= i < reading.args.len() ==> spec_boundary(
                        text,
                        (#[trigger] reading.args[i]).start as int,
                    ) && spec_boundary(text, reading.args[i].end as int)
                &&& forall|i: int|
                    0 <= i < reading.flags.len() ==> ((
                    #[trigger] reading.flags[i]).value matches Some(value) ==> spec_boundary(
                        text,
                        value.start as int,
                    ) && spec_boundary(text, value.end as int))
                &&& reading.rest matches Some(rest) ==> spec_boundary(text, rest as int)
            },
            Err(mistake) => mistake.kind is Malformed || spec_boundary(
                text,
                mistake.span.start as int,
            ) && spec_boundary(text, mistake.span.end as int),
        },
{
    if spec_fits(text.len() as int, mentions) {
        lemma_fits_apart(text.len() as int, mentions);
        lemma_read_whole(table, text, from, mentions);
        lemma_args_read(table, text, from, mentions, spec_reader(from));
        if let Ok(reading) = spec_read_on(table, text, mentions, spec_reader(from)) {
            assert forall|i: int| 0 <= i < reading.args.len() implies spec_boundary(
                text,
                (#[trigger] reading.args[i]).start as int,
            ) && spec_boundary(text, reading.args[i].end as int) by {
                lemma_word_end(text, mentions, reading.args[i].start as int);
            }
            assert forall|i: int| 0 <= i < reading.flags.len() implies ((
            #[trigger] reading.flags[i]).value matches Some(value) ==> spec_boundary(
                text,
                value.start as int,
            ) && spec_boundary(text, value.end as int)) by {
                if let Some(value) = reading.flags[i].value {
                    lemma_value(text, mentions, value.start as int);
                }
            }
        }
    }
}

/// CL-11. The mentions are looked at as
/// [`edit_mentions`](crate::composer::edit_mentions) looks at them (SL-6), and
/// mentions that are no list of the draft's refuse the command.
pub proof fn lemma_cl11_only_over_a_mention_list(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    caret: int,
)
    ensures
        spec_fits(text.len() as int, mentions) == crate::composer::spec_mentions_ok(
            text.len() as int,
            mentions,
        ),
        !crate::composer::spec_mentions_ok(text.len() as int, mentions) || from > text.len() ==> {
            &&& spec_read(table, text, from, mentions) == spec_slip(MistakeKind::Malformed, 0, 0)
            &&& spec_place_at(table, text, from, mentions, caret) == (SpotModel {
                place: Place::Nothing,
                open: Seq::empty(),
            })
        },
{
    lemma_fits(text.len() as int, mentions);
}

/// CL-6 and CL-8, for the values below: a command that has a last text and
/// neither a flag nor an argument, as a bot's may (component 160).
pub open(crate) spec fn spec_text_alone() -> TableModel {
    TableModel {
        flags: Seq::empty(),
        arguments: Arguments::None,
        follows: Follows::Reason { needed: false, flag: None },
    }
}

/// CL-6 and CL-8, for the values below: nothing but a text, from `at` on.
pub open(crate) spec fn spec_text_from(at: usize) -> Result<ReadingModel, Mistake> {
    Ok(ReadingModel { flags: Seq::empty(), args: Seq::empty(), rest: Some(at) })
}

/// CL-6 and CL-8, in values, for a command without flags whose last text is a
/// reason and no message: `--` still ends the flags, and what looks like one is
/// refused unless it is quoted or stands behind `--`.
pub proof fn lemma_cl8_no_flags_in_values()
    ensures
// `t`.

        spec_read(spec_text_alone(), seq![b't'], 0, Seq::empty()) == spec_text_from(0),
        // `-- t`.
        spec_read(spec_text_alone(), seq![b'-', b'-', b' ', b't'], 0, Seq::empty())
            == spec_text_from(3),
        // `-- --a`.
        spec_read(spec_text_alone(), seq![b'-', b'-', b' ', b'-', b'-', b'a'], 0, Seq::empty())
            == spec_text_from(3),
        // `t "--a"`.
        spec_read(
            spec_text_alone(),
            seq![b't', b' ', b'"', b'-', b'-', b'a', b'"'],
            0,
            Seq::empty(),
        ) == spec_text_from(0),
        // `-5`.
        spec_read(spec_text_alone(), seq![b'-', b'5'], 0, Seq::empty()) == spec_text_from(0),
        // `t --a`.
        spec_read(spec_text_alone(), seq![b't', b' ', b'-', b'-', b'a'], 0, Seq::empty()) == Err::<
            ReadingModel,
            Mistake,
        >(Mistake { kind: MistakeKind::FlagInReason, span: spec_plain(2, 5) }),
        // `--a`.
        spec_read(spec_text_alone(), seq![b'-', b'-', b'a'], 0, Seq::empty()) == Err::<
            ReadingModel,
            Mistake,
        >(Mistake { kind: MistakeKind::UnknownFlag, span: spec_plain(0, 3) }),
{
    assert(spec_read_whole(spec_text_alone(), seq![b't'], 0, Seq::empty()) == spec_text_from(0))
        by (compute_only);
    assert(spec_read_whole(spec_text_alone(), seq![b'-', b'-', b' ', b't'], 0, Seq::empty())
        == spec_text_from(3)) by (compute_only);
    assert(spec_read_whole(
        spec_text_alone(),
        seq![b'-', b'-', b' ', b'-', b'-', b'a'],
        0,
        Seq::empty(),
    ) == spec_text_from(3)) by (compute_only);
    assert(spec_read_whole(
        spec_text_alone(),
        seq![b't', b' ', b'"', b'-', b'-', b'a', b'"'],
        0,
        Seq::empty(),
    ) == spec_text_from(0)) by (compute_only);
    assert(spec_read_whole(spec_text_alone(), seq![b'-', b'5'], 0, Seq::empty()) == spec_text_from(
        0,
    )) by (compute_only);
    assert(spec_read_whole(spec_text_alone(), seq![b't', b' ', b'-', b'-', b'a'], 0, Seq::empty())
        == Err::<ReadingModel, Mistake>(
        Mistake { kind: MistakeKind::FlagInReason, span: spec_plain(2, 5) },
    )) by (compute_only);
    assert(spec_read_whole(spec_text_alone(), seq![b'-', b'-', b'a'], 0, Seq::empty()) == Err::<
        ReadingModel,
        Mistake,
    >(Mistake { kind: MistakeKind::UnknownFlag, span: spec_plain(0, 3) })) by (compute_only);
}

/// CL-12, in values: a quotation with an escaped mark, with an escaped
/// backslash before its end, with a backslash that escapes nothing, an empty
/// one, what is none, and spans that are no value.
pub proof fn lemma_cl12_unquoted_in_values()
    ensures
// `"a\"b"`.

        spec_unquote(seq![b'"', b'a', b'\\', b'"', b'b', b'"'], Seq::empty(), 0, 6) == seq![
            b'a',
            b'"',
            b'b',
        ],
        // `'a\\'`.
        spec_unquote(seq![b'\'', b'a', b'\\', b'\\', b'\''], Seq::empty(), 0, 5) == seq![
            b'a',
            b'\\',
        ],
        // `"\n'"`: the backslash stands before neither.
        spec_unquote(seq![b'"', b'\\', b'n', b'\'', b'"'], Seq::empty(), 0, 5) == seq![
            b'\\',
            b'n',
            b'\'',
        ],
        // `""`.
        spec_unquote(seq![b'"', b'"'], Seq::empty(), 0, 2) == Seq::<u8>::empty(),
        // `a\"`, and the quotation mark alone.
        spec_unquote(seq![b'a', b'\\', b'"'], Seq::empty(), 0, 3) == seq![b'a', b'\\', b'"'],
        spec_unquote(seq![b'"'], Seq::empty(), 0, 1) == seq![b'"'],
        // `"a"b"`, which is no quotation as a whole.
        spec_unquote(seq![b'"', b'a', b'"', b'b', b'"'], Seq::empty(), 0, 5) == seq![
            b'"',
            b'a',
            b'"',
            b'b',
            b'"',
        ],
        // The end before the start, and past the draft's end.
        spec_unquote(seq![b'a', b'b'], Seq::empty(), 2, 1) == Seq::<u8>::empty(),
        spec_unquote(seq![b'a', b'b'], Seq::empty(), 1, 3) == Seq::<u8>::empty(),
{
    reveal_with_fuel(spec_close, 7);
    reveal_with_fuel(spec_unescaped, 7);
}

/// CL-14. Completion says what the draft cut at the caret says when it is
/// read, for every table, by one that needs nothing, since what is still
/// missing at the caret may yet be typed
/// ([`lemma_cl21_what_is_missing_counts_last`]). With the text cut there, and
/// `count` mentions before the caret: the
/// caret ends an argument exactly where the cut draft's last argument ends
/// there; it stands in a value exactly where the cut draft's last flag's value
/// ends there, or where the cut draft is refused for a quotation still open or
/// for a value still to come behind white space; and it stands in the message
/// or the reason where the cut draft has one, right or wrong, but for a `-`
/// alone, which may become a flag. Nothing completes only where the cut draft
/// is refused.
pub proof fn lemma_cl14_completion_says_what_the_cut_draft_says(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    caret: int,
    count: int,
)
    requires
        text.len() <= usize::MAX,
        table.flags.len() <= usize::MAX,
        spec_fits(text.len() as int, mentions),
        0 <= from <= caret <= text.len(),
        caret == from && from > 0 ==> spec_space(text[from - 1]),
        0 <= count <= mentions.len(),
        forall|i: int| 0 <= i < count ==> (#[trigger] mentions[i]).end <= caret,
        forall|i: int| count <= i < mentions.len() ==> caret <= (#[trigger] mentions[i]).start,
    ensures
        ({
            let place = spec_place_at(table, text, from, mentions, caret).place;
            let read = spec_read(
                spec_needing_nothing(table),
                text.take(caret),
                from,
                mentions.take(count),
            );
            // A `-` alone, where a flag may stand.
            let dash = place == (Place::Flag { start: (caret - 1) as usize }) && text[caret - 1]
                == b'-';
            &&& place matches Place::Argument { start } ==> (read matches Ok(reading)
                ==> reading.args.len() > 0 && reading.args.last().start == start
                && reading.args.last().end == caret)
            &&& place is Argument <==> (read matches Ok(reading) && reading.args.len() > 0
                && reading.args.last().end == caret)
            &&& place matches Place::Value { flag, start } ==> match read {
                Ok(reading) => reading.flags.len() > 0 && reading.flags.last().flag == flag && (
                reading.flags.last().value matches Some(value) && value.start == start && value.end
                    == caret),
                Err(mistake) => mistake.kind == (MistakeKind::UnclosedQuote { flag })
                    && mistake.span.start == start || mistake.kind == (MistakeKind::MissingValue {
                    flag,
                }) && start == caret && spec_space(text[caret - 1]),
            }
            &&& place is Value <==> match read {
                Ok(reading) => reading.flags.len() > 0 && (reading.flags.last().value matches Some(
                    value,
                ) && value.end == caret),
                Err(mistake) => mistake.kind is UnclosedQuote || mistake.kind is MissingValue
                    && spec_space(text[caret - 1]),
            }
            &&& place matches Place::Rest { start } ==> match read {
                Ok(reading) => reading.rest == Some(start),
                Err(mistake) => mistake.kind is FlagInReason && start <= mistake.span.start
                    || mistake.kind is ReasonTwice && start == mistake.span.start,
            }
            &&& (read matches Ok(reading) && reading.rest is Some) ==> place is Rest || dash && (
            read matches Ok(reading) && reading.rest == Some((caret - 1) as usize))
            &&& (read matches Err(mistake) && mistake.kind is FlagInReason) ==> place is Rest
            &&& (read matches Err(mistake) && mistake.kind is ReasonTwice) ==> place is Rest || dash
            &&& place is Between ==> (read matches Ok(reading) && reading.rest is None) && (caret
                == from || spec_space(text[caret - 1]))
            &&& place is Nothing ==> read is Err
        }),
{
    let cut = text.take(caret);
    let first = mentions.take(count);
    let least = spec_needing_nothing(table);
    let start = spec_reader(from);
    lemma_fits_apart(text.len() as int, mentions);
    lemma_first_mentions(mentions, caret, count);
    lemma_alike_read(least, cut, mentions, first, start);
    lemma_needs_count_last(table, cut, from, mentions);
    lemma_spot_says(table, cut, from, mentions, start);
}

/// CL-14. What runs is what completion said. Of a command that is read without
/// a mistake, at every caret in an argument and at its end the place is that
/// argument, from the same first byte; in a value and at its end, that flag's
/// value; and in the message or the reason, that. Only behind the first byte
/// of a message or a reason that starts with `-` may a flag be offered, and only
/// behind the first byte of one that starts with `*`, of a command that was
/// given nobody, an argument: there `*` may still be everybody.
pub proof fn lemma_cl14_what_runs_is_what_completed(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    caret: int,
)
    requires
        text.len() <= usize::MAX,
        table.flags.len() <= usize::MAX,
        0 <= from < caret <= text.len(),
        forall|i: int|
            0 <= i < mentions.len() ==> !((#[trigger] mentions[i]).start < caret < mentions[i].end),
    ensures
        spec_read(table, text, from, mentions) matches Ok(reading) ==> {
            let place = spec_place_at(table, text, from, mentions, caret).place;
            &&& forall|i: int|
                0 <= i < reading.args.len() && (#[trigger] reading.args[i]).start < caret
                    <= reading.args[i].end ==> place == (Place::Argument {
                    start: reading.args[i].start,
                })
            &&& forall|i: int|
                0 <= i < reading.flags.len() ==> ((#[trigger] reading.flags[i]).value matches Some(
                    value,
                ) ==> (value.start < caret <= value.end ==> place == (Place::Value {
                    flag: reading.flags[i].flag,
                    start: value.start,
                })))
            &&& reading.rest matches Some(rest) ==> (rest < caret ==> place == (Place::Rest {
                start: rest,
            }) || place == (Place::Flag { start: rest }) && caret == rest + 1 && text[rest as int]
                == b'-' || place == (Place::Argument { start: rest }) && caret == rest + 1
                && text[rest as int] == b'*' && reading.args.len() == 0)
        },
{
    if spec_fits(text.len() as int, mentions) {
        lemma_fits_apart(text.len() as int, mentions);
        lemma_runs(table, text, from, mentions, spec_reader(from), caret);
    }
}

/// CL-13. The flags offered, in plain terms: a flag of the table is offered
/// exactly where a flag may stand, it was not given in an earlier word or may
/// be given any number of times, and it has a name or a letter that can be
/// typed.
pub proof fn lemma_cl13_which_flags_are_offered(
    flags: Seq<FlagModel>,
    given: Seq<Given>,
    flag: usize,
)
    requires
        flags.len() <= usize::MAX,
    ensures
        spec_open(flags, given, flags.len() as int).contains(flag) <==> flag < flags.len() && (
        flags[flag as int].takes is Many || forall|i: int|
            0 <= i < given.len() ==> (#[trigger] given[i]).flag != flag) && ((
        flags[flag as int].short matches Some(letter) && spec_letter(letter)) || spec_letters_begin(
            flags,
            Seq::empty(),
            flag as int,
        )),
{
    lemma_open(flags, given, flags.len() as int);
    lemma_was_given(given, flag as int);
    if flag < flags.len() {
        lemma_letters_begin(flags, Seq::empty(), flag as int);
        assert(flags[flag as int].long.subrange(0, 0) =~= Seq::<u8>::empty());
    }
}

/// CL-15. The name behind white space is the name the command would have
/// without it: the draft from its first slash on is a command (SL-3) whose name
/// ends where this one does, or behind it, where white space that is not one of
/// SL-3's four ends this one. And a draft that is a command, an escaped message
/// or a message without a slash first has none.
pub proof fn lemma_cl15_the_name_a_command_would_have(text: Seq<u8>)
    requires
        text.len() <= usize::MAX,
    ensures
        spec_behind_space(text) matches Some(name) ==> {
            let draft = text.skip(name.start - 1);
            let end = name.end - (name.start - 1);
            &&& name.start >= 2
            &&& crate::composer::spec_is_message(text)
            &&& crate::composer::spec_is_command(draft)
            &&& crate::composer::spec_name_end(draft, end) || spec_wide(text, name.end as int) > 0
                && (forall|i: int| 1 <= i < end ==> !spec_space(#[trigger] draft[i]))
        },
        !crate::composer::spec_is_message(text) ==> spec_behind_space(text) is None,
        forall|lead: int| #[trigger]
            crate::composer::spec_is_command(text.skip(lead)) && 0 < lead < text.len() && (forall|
                i: int,
            |
                0 <= i < lead ==> spec_space(#[trigger] text[i])) ==> (spec_behind_space(
                text,
            ) matches Some(name) && name.start == lead + 1),
{
    lemma_name_behind_space(text);
}

/// CL-15, in values: a name behind a space, behind a line feed, none behind the
/// slash, and one behind a wide space that another ends.
pub proof fn lemma_cl15_names_in_values()
    ensures
// ` /k a`.

        spec_behind_space(seq![b' ', b'/', b'k', b' ', b'a']) == Some(Name { start: 2, end: 3 }),
        // `\n /k`.
        spec_behind_space(seq![b'\n', b' ', b'/', b'k']) == Some(Name { start: 3, end: 4 }),
        // ` /`.
        spec_behind_space(seq![b' ', b'/']) == Some(Name { start: 2, end: 2 }),
        // `\u{3000}/k\u{3000}a`.
        spec_behind_space(seq![0xe3u8, 0x80u8, 0x80u8, b'/', b'k', 0xe3u8, 0x80u8, 0x80u8, b'a'])
            == Some(Name { start: 4, end: 5 }),
{
    assert(spec_behind_space(seq![b' ', b'/', b'k', b' ', b'a']) == Some(Name { start: 2, end: 3 }))
        by (compute_only);
    assert(spec_behind_space(seq![b'\n', b' ', b'/', b'k']) == Some(Name { start: 3, end: 4 }))
        by (compute_only);
    assert(spec_behind_space(seq![b' ', b'/']) == Some(Name { start: 2, end: 2 }))
        by (compute_only);
    assert(spec_behind_space(seq![0xe3u8, 0x80u8, 0x80u8, b'/', b'k', 0xe3u8, 0x80u8, 0x80u8, b'a'])
        == Some(Name { start: 4, end: 5 })) by (compute_only);
}

/// CL-15, in values: two slashes, a command, a slash behind a letter, white
/// space alone and nothing.
pub proof fn lemma_cl15_no_names_in_values()
    ensures
// A space, two slashes and `k`.

        spec_behind_space(seq![b' ', b'/', b'/', b'k']) is None,
        // `/k`.
        spec_behind_space(seq![b'/', b'k']) is None,
        // ` a/k`.
        spec_behind_space(seq![b' ', b'a', b'/', b'k']) is None,
        // `  `.
        spec_behind_space(seq![b' ', b' ']) is None,
        // ``.
        spec_behind_space(Seq::empty()) is None,
{
    assert(spec_behind_space(seq![b' ', b'/', b'/', b'k']) is None) by (compute_only);
    assert(spec_behind_space(seq![b'/', b'k']) is None) by (compute_only);
    assert(spec_behind_space(seq![b' ', b'a', b'/', b'k']) is None) by (compute_only);
    assert(spec_behind_space(seq![b' ', b' ']) is None) by (compute_only);
    assert(spec_behind_space(Seq::empty()) is None) by (compute_only);
}

/// CL-16. Each slip leads to a near name, wherever it is made.
pub proof fn lemma_cl16_every_slip_is_near(name: Seq<u8>, at: int, byte: u8)
    requires
        0 <= at <= name.len(),
    ensures
        at < name.len() && name[at] != byte ==> spec_near(name, name.update(at, byte)),
        at < name.len() ==> spec_near(name, name.remove(at)),
        spec_near(name, name.insert(at, byte)),
        at + 1 < name.len() && name[at] != name[at + 1] ==> spec_near(
            name,
            name.update(at, name[at + 1]).update(at + 1, name[at]),
        ),
{
    if at < name.len() && name[at] != byte {
        let other = name.update(at, byte);
        assert(name.update(at, other[at]) == other);
    }
    let longer = name.insert(at, byte);
    assert(longer.remove(at) =~= name);
    if at + 1 < name.len() && name[at] != name[at + 1] {
        assert(spec_swapped(name, at) == name.update(at, name[at + 1]).update(at + 1, name[at]));
    }
}

/// CL-16. Near is mutual, never of a name and itself, and never of two whose
/// lengths differ by more than one.
pub proof fn lemma_cl16_near_is_mutual(a: Seq<u8>, b: Seq<u8>)
    ensures
        spec_near(a, b) == spec_near(b, a),
        !spec_near(a, a),
        spec_near(a, b) ==> -1 <= a.len() - b.len() <= 1,
{
    if spec_near(a, b) {
        lemma_near_back(a, b);
    }
    if spec_near(b, a) {
        lemma_near_back(b, a);
    }
}

/// CL-16, in values: `kick` typed `kcik`, `kic`, `kicks` and `kack`; and what
/// is two slips away: `ban` and `nab`, `op` and `deop`, `ab` and `cd`.
pub proof fn lemma_cl16_in_values()
    ensures
        spec_near(seq![b'k', b'c', b'i', b'k'], seq![b'k', b'i', b'c', b'k']),
        spec_near(seq![b'k', b'i', b'c'], seq![b'k', b'i', b'c', b'k']),
        spec_near(seq![b'k', b'i', b'c', b'k', b's'], seq![b'k', b'i', b'c', b'k']),
        spec_near(seq![b'k', b'a', b'c', b'k'], seq![b'k', b'i', b'c', b'k']),
        !spec_near(seq![b'b', b'a', b'n'], seq![b'n', b'a', b'b']),
        !spec_near(seq![b'o', b'p'], seq![b'd', b'e', b'o', b'p']),
        !spec_near(seq![b'a', b'b'], seq![b'c', b'd']),
{
    lemma_near_by(seq![b'k', b'c', b'i', b'k'], seq![b'k', b'i', b'c', b'k'], 1);
    lemma_near_by(seq![b'k', b'i', b'c'], seq![b'k', b'i', b'c', b'k'], 3);
    lemma_near_by(seq![b'k', b'i', b'c', b'k', b's'], seq![b'k', b'i', b'c', b'k'], 4);
    lemma_near_by(seq![b'k', b'a', b'c', b'k'], seq![b'k', b'i', b'c', b'k'], 1);
}

/// CL-17. Without a `*`, a pattern describes itself alone.
pub proof fn lemma_cl17_without_a_star(pattern: Seq<u8>, id: Seq<u8>)
    requires
        forall|i: int| 0 <= i < pattern.len() ==> (#[trigger] pattern[i]) != b'*',
    ensures
        spec_matches(pattern, id) <==> pattern == id,
{
    lemma_literal(pattern, id, pattern.len() as int);
    if spec_matches(pattern, id) {
        assert(pattern =~= id);
    }
}

/// CL-17. With one `*`, a pattern describes the IDs that start with what stands
/// before it and end with what stands behind it, the two apart.
pub proof fn lemma_cl17_around_a_star(before: Seq<u8>, behind: Seq<u8>, id: Seq<u8>)
    requires
        forall|i: int| 0 <= i < before.len() ==> (#[trigger] before[i]) != b'*',
        forall|i: int| 0 <= i < behind.len() ==> (#[trigger] behind[i]) != b'*',
    ensures
        spec_matches(before + seq![b'*'] + behind, id) <==> {
            &&& id.len() >= before.len() + behind.len()
            &&& id.subrange(0, before.len() as int) == before
            &&& id.subrange(id.len() - behind.len(), id.len() as int) == behind
        },
{
    let pattern = before + seq![b'*'] + behind;
    let start = before.len() as int;
    let tail = pattern.skip(start);
    let rest = id.skip(start);
    lemma_literal(pattern, id, start);
    assert(tail.drop_first() =~= behind);
    if spec_matches(pattern, id) {
        assert forall|i: int| 0 <= i < start implies id[i] == before[i] by {
            assert(pattern[i] == id[i]);
        }
        assert(id.subrange(0, start) =~= before);
        let at = lemma_star(tail, rest);
        lemma_cl17_without_a_star(behind, rest.skip(at));
        assert(rest.skip(at) =~= id.subrange(id.len() - behind.len(), id.len() as int));
    }
    if id.len() >= start + behind.len() && id.subrange(0, start) == before && id.subrange(
        id.len() - behind.len(),
        id.len() as int,
    ) == behind {
        let at = rest.len() - behind.len();
        assert(rest.skip(at) =~= behind);
        lemma_cl17_without_a_star(behind, behind);
        lemma_star_from(tail, rest, at);
    }
}

/// CL-17, in values: `@*:b.c` over IDs of that server, of one whose name only
/// starts so, and of another.
pub proof fn lemma_cl17_servers_in_values()
    ensures
// `@*:b.c` and `@a:b.c`.

        spec_matches(
            seq![b'@', b'*', b':', b'b', b'.', b'c'],
            seq![b'@', b'a', b':', b'b', b'.', b'c'],
        ),
        // `@*:b.c` and `@:b.c`.
        spec_matches(seq![b'@', b'*', b':', b'b', b'.', b'c'], seq![b'@', b':', b'b', b'.', b'c']),
        // `@*:b.c` and `@a:b.cd`.
        !spec_matches(
            seq![b'@', b'*', b':', b'b', b'.', b'c'],
            seq![b'@', b'a', b':', b'b', b'.', b'c', b'd'],
        ),
        // `@*:b.c` and `@a:bxc`.
        !spec_matches(
            seq![b'@', b'*', b':', b'b', b'.', b'c'],
            seq![b'@', b'a', b':', b'b', b'x', b'c'],
        ),
{
    assert(spec_matches(
        seq![b'@', b'*', b':', b'b', b'.', b'c'],
        seq![b'@', b'a', b':', b'b', b'.', b'c'],
    )) by (compute_only);
    assert(spec_matches(
        seq![b'@', b'*', b':', b'b', b'.', b'c'],
        seq![b'@', b':', b'b', b'.', b'c'],
    )) by (compute_only);
    assert(!spec_matches(
        seq![b'@', b'*', b':', b'b', b'.', b'c'],
        seq![b'@', b'a', b':', b'b', b'.', b'c', b'd'],
    )) by (compute_only);
    assert(!spec_matches(
        seq![b'@', b'*', b':', b'b', b'.', b'c'],
        seq![b'@', b'a', b':', b'b', b'x', b'c'],
    )) by (compute_only);
}

/// CL-17, in values: a pattern that has to give a byte back, `?`, which is a
/// byte like any other, letters of another case, and stars alone.
pub proof fn lemma_cl17_bytes_in_values()
    ensures
// `*ab` and `aabab`.

        spec_matches(seq![b'*', b'a', b'b'], seq![b'a', b'a', b'b', b'a', b'b']),
        // `a?` and `ab`.
        !spec_matches(seq![b'a', b'?'], seq![b'a', b'b']),
        // `a?` and `a?`.
        spec_matches(seq![b'a', b'?'], seq![b'a', b'?']),
        // `A` and `a`.
        !spec_matches(seq![b'A'], seq![b'a']),
        // `**` and ``.
        spec_matches(seq![b'*', b'*'], Seq::empty()),
{
    assert(spec_matches(seq![b'*', b'a', b'b'], seq![b'a', b'a', b'b', b'a', b'b']))
        by (compute_only);
    assert(!spec_matches(seq![b'a', b'?'], seq![b'a', b'b'])) by (compute_only);
    assert(spec_matches(seq![b'a', b'?'], seq![b'a', b'?'])) by (compute_only);
    assert(!spec_matches(seq![b'A'], seq![b'a'])) by (compute_only);
    assert(spec_matches(seq![b'*', b'*'], Seq::empty())) by (compute_only);
}

/// CL-18, in values: patterns that name everybody, however they are written.
pub proof fn lemma_cl18_everybody_in_values()
    ensures
// `*`.

        spec_names_everybody(seq![b'*']),
        // `**`.
        spec_names_everybody(seq![b'*', b'*']),
        // `@*`.
        spec_names_everybody(seq![b'@', b'*']),
        // `@*:*`.
        spec_names_everybody(seq![b'@', b'*', b':', b'*']),
        // `*:*`.
        spec_names_everybody(seq![b'*', b':', b'*']),
{
    lemma_everybody(seq![b'*']);
    assert(spec_matches(seq![b'*'], seq![b'@', b'x', b':', b'y'])) by (compute_only);
    assert(spec_matches(seq![b'*'], seq![b'@', b'z', b':', b'w'])) by (compute_only);
    lemma_everybody(seq![b'*', b'*']);
    assert(spec_matches(seq![b'*', b'*'], seq![b'@', b'x', b':', b'y'])) by (compute_only);
    assert(spec_matches(seq![b'*', b'*'], seq![b'@', b'z', b':', b'w'])) by (compute_only);
    lemma_everybody(seq![b'@', b'*']);
    assert(spec_matches(seq![b'@', b'*'], seq![b'@', b'x', b':', b'y'])) by (compute_only);
    assert(spec_matches(seq![b'@', b'*'], seq![b'@', b'z', b':', b'w'])) by (compute_only);
    lemma_everybody(seq![b'@', b'*', b':', b'*']);
    assert(spec_matches(seq![b'@', b'*', b':', b'*'], seq![b'@', b'x', b':', b'y']))
        by (compute_only);
    assert(spec_matches(seq![b'@', b'*', b':', b'*'], seq![b'@', b'z', b':', b'w']))
        by (compute_only);
    lemma_everybody(seq![b'*', b':', b'*']);
    assert(spec_matches(seq![b'*', b':', b'*'], seq![b'@', b'x', b':', b'y'])) by (compute_only);
    assert(spec_matches(seq![b'*', b':', b'*'], seq![b'@', b'z', b':', b'w'])) by (compute_only);
}

/// CL-18, in values: patterns that name some, or nobody.
pub proof fn lemma_cl18_some_in_values()
    ensures
// ``.

        !spec_names_everybody(Seq::empty()),
        // `@a*`.
        !spec_names_everybody(seq![b'@', b'a', b'*']),
        // `@*:a`.
        !spec_names_everybody(seq![b'@', b'*', b':', b'a']),
        // `@*.*`.
        !spec_names_everybody(seq![b'@', b'*', b'.', b'*']),
        // `?*`.
        !spec_names_everybody(seq![b'?', b'*']),
{
    lemma_everybody(Seq::empty());
    assert(!spec_matches(Seq::empty(), seq![b'@', b'z', b':', b'w'])) by (compute_only);
    lemma_everybody(seq![b'@', b'a', b'*']);
    assert(!spec_matches(seq![b'@', b'a', b'*'], seq![b'@', b'z', b':', b'w'])) by (compute_only);
    lemma_everybody(seq![b'@', b'*', b':', b'a']);
    assert(!spec_matches(seq![b'@', b'*', b':', b'a'], seq![b'@', b'z', b':', b'w']))
        by (compute_only);
    lemma_everybody(seq![b'@', b'*', b'.', b'*']);
    assert(!spec_matches(seq![b'@', b'*', b'.', b'*'], seq![b'@', b'z', b':', b'w']))
        by (compute_only);
    lemma_everybody(seq![b'?', b'*']);
    assert(!spec_matches(seq![b'?', b'*'], seq![b'@', b'z', b':', b'w'])) by (compute_only);
}

/// CL-22, in values: a whole user ID, a bare name, a pattern, which would be an
/// old user ID, and a sign alone.
pub proof fn lemma_cl22_people_in_values()
    ensures
// `@a:b`.

        spec_target(seq![b'@', b'a', b':', b'b']) is User,
        // `@a`.
        spec_target(seq![b'@', b'a']) is Bare,
        // `@*:b`.
        spec_target(seq![b'@', b'*', b':', b'b']) is Pattern,
        // `@`.
        spec_target(seq![b'@']) is Bare,
{
    lemma_short_name(seq![b'@', b'a', b':', b'b'], b'@');
    let pattern = seq![b'@', b'*', b':', b'b'];
    let sign = seq![b'@'];
    assert(sign[0] != b'*');
}

/// CL-22, in values: `*` is a pattern, and CL-18 says of whom: of everybody. A
/// `*` beside anything else that does not start with `@` makes none, so `**`,
/// `*:b` and `a*` are bare names, and a room is not found by one either.
pub proof fn lemma_cl22_a_star_alone_in_values()
    ensures
// `*`.

        spec_target(seq![b'*']) is Pattern,
        spec_names_everybody(seq![b'*']),
        // `**`.
        spec_target(seq![b'*', b'*']) is Bare,
        // `*:b`.
        spec_target(seq![b'*', b':', b'b']) is Bare,
        // `a*`.
        spec_target(seq![b'a', b'*']) is Bare,
        // `#*`.
        spec_target(seq![b'#', b'*']) is Bare,
{
    lemma_cl18_everybody_in_values();
    let other = seq![b'*', b':', b'b'];
    assert(other[1] != b'*');
    let bare = seq![b'a', b'*'];
    assert(bare[0] != b'*');
    let room = seq![b'#', b'*'];
    assert(room[0] != b'*');
}

/// CL-22, in values: a whole address, a room ID with and without a server, a
/// bare name, and no name at all.
pub proof fn lemma_cl22_rooms_in_values()
    ensures
// `#a:b`.

        spec_target(seq![b'#', b'a', b':', b'b']) is Room,
        // `!a:b`.
        spec_target(seq![b'!', b'a', b':', b'b']) is Room,
        // `!a`.
        spec_target(seq![b'!', b'a']) is Room,
        // `#a`.
        spec_target(seq![b'#', b'a']) is Bare,
        // ``.
        spec_target(Seq::empty()) is Bare,
{
    lemma_short_name(seq![b'#', b'a', b':', b'b'], b'#');
    let word = seq![b'!', b'a'];
}

/// A table for the values below: `--in` and `-i` take any number of values,
/// `--dry-run` and `-n` none, `--reason` and `-r` one, and `--red`, which has
/// no letter, none. They are flags 0 to 3.
pub open spec fn spec_sample(arguments: Arguments, follows: Follows) -> TableModel {
    TableModel {
        flags: seq![
            FlagModel { long: seq![b'i', b'n'], short: Some(b'i'), takes: Takes::Many },
            FlagModel {
                long: seq![b'd', b'r', b'y', b'-', b'r', b'u', b'n'],
                short: Some(b'n'),
                takes: Takes::Nothing,
            },
            FlagModel {
                long: seq![b'r', b'e', b'a', b's', b'o', b'n'],
                short: Some(b'r'),
                takes: Takes::One,
            },
            FlagModel { long: seq![b'r', b'e', b'd'], short: None, takes: Takes::Nothing },
        ],
        arguments,
        follows,
    }
}

/// People, any number and none needed, for the values below.
pub open spec fn spec_people() -> Arguments {
    Arguments::People { least: 0, most: None }
}

/// A message that is not needed, for the values below.
pub open spec fn spec_message() -> Follows {
    Follows::Message { needed: false }
}

/// A reason that is not needed and that `--reason` gives too, for the values
/// below.
pub open spec fn spec_reason() -> Follows {
    Follows::Reason { needed: false, flag: Some(2) }
}

/// What `text`, a draft without mentions and without its command's name, says
/// to a command with the sample's flags, for the values below.
pub open spec fn spec_said(arguments: Arguments, follows: Follows, text: Seq<u8>) -> Result<
    ReadingModel,
    Mistake,
> {
    spec_read(spec_sample(arguments, follows), text, 0, Seq::empty())
}

/// What stands at the caret of such a draft, for the values below.
pub open spec fn spec_shown(
    arguments: Arguments,
    follows: Follows,
    text: Seq<u8>,
    caret: int,
) -> SpotModel {
    spec_place_at(spec_sample(arguments, follows), text, 0, Seq::empty(), caret)
}

/// A command without a mistake, for the values below.
pub open spec fn spec_got(flags: Seq<Given>, args: Seq<Span>, rest: Option<usize>) -> Result<
    ReadingModel,
    Mistake,
> {
    Ok(ReadingModel { flags, args, rest })
}

/// A mistake whose span holds no mention, for the values below.
pub open spec fn spec_slip(kind: MistakeKind, start: usize, end: usize) -> Result<
    ReadingModel,
    Mistake,
> {
    Err(Mistake { kind, span: spec_plain(start, end) })
}

/// A span that holds no mention, for the values below.
pub open spec fn spec_plain(start: usize, end: usize) -> Span {
    Span { start, end, holds: Holds::Text }
}

/// A flag given without a value, for the values below.
pub open spec fn spec_bare(flag: usize) -> Given {
    Given { flag, value: None }
}

/// A flag given with a value that holds no mention, for the values below.
pub open spec fn spec_valued(flag: usize, start: usize, end: usize) -> Given {
    Given { flag, value: Some(spec_plain(start, end)) }
}

/// CL-1, in values: words parted by each kind of white space, and nothing at
/// all.
pub proof fn lemma_cl1_words_in_values()
    ensures
// ` @a\t@b\n x`.

        spec_said(
            spec_people(),
            spec_reason(),
            seq![b' ', b'@', b'a', b'\t', b'@', b'b', b'\n', b' ', b'x'],
        ) == spec_got(Seq::empty(), seq![spec_plain(1, 3), spec_plain(4, 6)], Some(8)),
        // ``.
        spec_said(spec_people(), Follows::Nothing, Seq::empty()) == spec_got(
            Seq::empty(),
            Seq::empty(),
            None,
        ),
        // ` \r`.
        spec_said(spec_people(), Follows::Nothing, seq![b' ', b'\r']) == spec_got(
            Seq::empty(),
            Seq::empty(),
            None,
        ),
{
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b' ', b'@', b'a', b'\t', b'@', b'b', b'\n', b' ', b'x'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), seq![spec_plain(1, 3), spec_plain(4, 6)], Some(8)))
        by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), Follows::Nothing),
        Seq::empty(),
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), Seq::empty(), None)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), Follows::Nothing),
        seq![b' ', b'\r'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), Seq::empty(), None)) by (compute_only);
}

/// CL-1, in values: a mention with white space in its name, one with a comma
/// behind it, and one with another name right behind it.
pub proof fn lemma_cl1_mentions_in_values()
    ensures
// `@a b c`, with a mention at `@a b`.

        spec_read(
            spec_sample(spec_people(), spec_reason()),
            seq![b'@', b'a', b' ', b'b', b' ', b'c'],
            0,
            seq![Mention { start: 0, end: 4 }],
        ) == spec_got(
            Seq::empty(),
            seq![Span { start: 0, end: 4, holds: Holds::Mention(0) }],
            Some(5),
        ),
        // `@a b, c`, with a mention at `@a b`.
        spec_read(
            spec_sample(spec_people(), spec_reason()),
            seq![b'@', b'a', b' ', b'b', b',', b' ', b'c'],
            0,
            seq![Mention { start: 0, end: 4 }],
        ) == spec_got(Seq::empty(), seq![Span { start: 0, end: 5, holds: Holds::Mixed }], Some(6)),
        // `@a b@c`, with a mention at `@a b`.
        spec_read(
            spec_sample(spec_people(), spec_reason()),
            seq![b'@', b'a', b' ', b'b', b'@', b'c'],
            0,
            seq![Mention { start: 0, end: 4 }],
        ) == spec_got(Seq::empty(), seq![Span { start: 0, end: 6, holds: Holds::Mixed }], None),
{
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'b', b' ', b'c'],
        0,
        seq![Mention { start: 0, end: 4 }],
    ) == spec_got(Seq::empty(), seq![Span { start: 0, end: 4, holds: Holds::Mention(0) }], Some(5)))
        by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'b', b',', b' ', b'c'],
        0,
        seq![Mention { start: 0, end: 4 }],
    ) == spec_got(Seq::empty(), seq![Span { start: 0, end: 5, holds: Holds::Mixed }], Some(6)))
        by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'b', b'@', b'c'],
        0,
        seq![Mention { start: 0, end: 4 }],
    ) == spec_got(Seq::empty(), seq![Span { start: 0, end: 6, holds: Holds::Mixed }], None))
        by (compute_only);
}

/// CL-2, in values: a long flag written whole, also where it begins another
/// name, and cut short as far as one name begins so.
pub proof fn lemma_cl2_whole_and_cut_names_in_values()
    ensures
// `--dry-run`.

        spec_said(
            Arguments::None,
            Follows::Nothing,
            seq![b'-', b'-', b'd', b'r', b'y', b'-', b'r', b'u', b'n'],
        ) == spec_got(seq![spec_bare(1)], Seq::empty(), None),
        // `--d`.
        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'-', b'd']) == spec_got(
            seq![spec_bare(1)],
            Seq::empty(),
            None,
        ),
        // `--red`.
        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'-', b'r', b'e', b'd'])
            == spec_got(seq![spec_bare(3)], Seq::empty(), None),
        // `--rea=a`.
        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'-', b'r', b'e', b'a', b'=', b'a'])
            == spec_got(seq![spec_valued(2, 6, 7)], Seq::empty(), None),
{
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'-', b'd', b'r', b'y', b'-', b'r', b'u', b'n'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_bare(1)], Seq::empty(), None)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'-', b'd'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_bare(1)], Seq::empty(), None)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'-', b'r', b'e', b'd'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_bare(3)], Seq::empty(), None)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'-', b'r', b'e', b'a', b'=', b'a'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_valued(2, 6, 7)], Seq::empty(), None)) by (compute_only);
}

/// CL-2, in values: a name cut too short, an unknown one, one in other letters,
/// and none.
pub proof fn lemma_cl2_wrong_names_in_values()
    ensures
// `--re`.

        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'-', b'r', b'e']) == spec_slip(
            MistakeKind::AmbiguousFlag,
            0,
            4,
        ),
        // `--rex`.
        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'-', b'r', b'e', b'x'])
            == spec_slip(MistakeKind::UnknownFlag, 0, 5),
        // `--Red`.
        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'-', b'R', b'e', b'd'])
            == spec_slip(MistakeKind::UnknownFlag, 0, 5),
        // `--=a`.
        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'-', b'=', b'a']) == spec_slip(
            MistakeKind::UnknownFlag,
            0,
            2,
        ),
{
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'-', b'r', b'e'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::AmbiguousFlag, 0, 4)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'-', b'r', b'e', b'x'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::UnknownFlag, 0, 5)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'-', b'R', b'e', b'd'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::UnknownFlag, 0, 5)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'-', b'=', b'a'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::UnknownFlag, 0, 2)) by (compute_only);
}

/// CL-2 and CL-3, in values: a mention is no part of a flag, though its text
/// would be a name, a letter or a `=`.
pub proof fn lemma_cl2_mentions_are_no_names_in_values()
    ensures
// `--red`, with a mention at `red`.

        spec_read(
            spec_sample(Arguments::None, spec_reason()),
            seq![b'-', b'-', b'r', b'e', b'd'],
            0,
            seq![Mention { start: 2, end: 5 }],
        ) == Err::<ReadingModel, Mistake>(
            Mistake {
                kind: MistakeKind::UnknownFlag,
                span: Span { start: 0, end: 5, holds: Holds::Mixed },
            },
        ),
        // `--in=a`, with a mention at `=a`.
        spec_read(
            spec_sample(Arguments::None, spec_reason()),
            seq![b'-', b'-', b'i', b'n', b'=', b'a'],
            0,
            seq![Mention { start: 4, end: 6 }],
        ) == Err::<ReadingModel, Mistake>(
            Mistake {
                kind: MistakeKind::UnknownFlag,
                span: Span { start: 0, end: 6, holds: Holds::Mixed },
            },
        ),
        // `-n`, with a mention at `n`.
        spec_read(
            spec_sample(Arguments::None, spec_reason()),
            seq![b'-', b'n'],
            0,
            seq![Mention { start: 1, end: 2 }],
        ) == Err::<ReadingModel, Mistake>(
            Mistake {
                kind: MistakeKind::UnknownFlag,
                span: Span { start: 1, end: 2, holds: Holds::Mention(0) },
            },
        ),
        // `-n@a b`, with a mention at `@a b`.
        spec_read(
            spec_sample(spec_people(), spec_reason()),
            seq![b'-', b'n', b'@', b'a', b' ', b'b'],
            0,
            seq![Mention { start: 2, end: 6 }],
        ) == Err::<ReadingModel, Mistake>(
            Mistake {
                kind: MistakeKind::UnknownFlag,
                span: Span { start: 2, end: 6, holds: Holds::Mention(0) },
            },
        ),
{
    assert(spec_read_whole(
        spec_sample(Arguments::None, spec_reason()),
        seq![b'-', b'-', b'r', b'e', b'd'],
        0,
        seq![Mention { start: 2, end: 5 }],
    ) == Err::<ReadingModel, Mistake>(
        Mistake {
            kind: MistakeKind::UnknownFlag,
            span: Span { start: 0, end: 5, holds: Holds::Mixed },
        },
    )) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, spec_reason()),
        seq![b'-', b'-', b'i', b'n', b'=', b'a'],
        0,
        seq![Mention { start: 4, end: 6 }],
    ) == Err::<ReadingModel, Mistake>(
        Mistake {
            kind: MistakeKind::UnknownFlag,
            span: Span { start: 0, end: 6, holds: Holds::Mixed },
        },
    )) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, spec_reason()),
        seq![b'-', b'n'],
        0,
        seq![Mention { start: 1, end: 2 }],
    ) == Err::<ReadingModel, Mistake>(
        Mistake {
            kind: MistakeKind::UnknownFlag,
            span: Span { start: 1, end: 2, holds: Holds::Mention(0) },
        },
    )) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'n', b'@', b'a', b' ', b'b'],
        0,
        seq![Mention { start: 2, end: 6 }],
    ) == Err::<ReadingModel, Mistake>(
        Mistake {
            kind: MistakeKind::UnknownFlag,
            span: Span { start: 2, end: 6, holds: Holds::Mention(0) },
        },
    )) by (compute_only);
}

/// CL-3, in values: letters together, the last with its value in the next word
/// or right behind it.
pub proof fn lemma_cl3_letters_together_in_values()
    ensures
// `-nr ab`.

        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'n', b'r', b' ', b'a', b'b'])
            == spec_got(seq![spec_bare(1), spec_valued(2, 4, 6)], Seq::empty(), None),
        // `-nrab`.
        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'n', b'r', b'a', b'b'])
            == spec_got(seq![spec_bare(1), spec_valued(2, 3, 5)], Seq::empty(), None),
        // `-n -n`.
        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'n', b' ', b'-', b'n'])
            == spec_got(seq![spec_bare(1), spec_bare(1)], Seq::empty(), None),
{
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'n', b'r', b' ', b'a', b'b'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_bare(1), spec_valued(2, 4, 6)], Seq::empty(), None)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'n', b'r', b'a', b'b'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_bare(1), spec_valued(2, 3, 5)], Seq::empty(), None)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'n', b' ', b'-', b'n'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_bare(1), spec_bare(1)], Seq::empty(), None)) by (compute_only);
}

/// CL-3, in values: letters that no flag has, one of two bytes among them, and
/// what is no letter.
pub proof fn lemma_cl3_letters_no_flag_has_in_values()
    ensures
// `-nx`.

        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'n', b'x']) == spec_slip(
            MistakeKind::UnknownFlag,
            2,
            3,
        ),
        // `-né`.
        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'n', 0xc3u8, 0xa9u8]) == spec_slip(
            MistakeKind::UnknownFlag,
            2,
            4,
        ),
        // `-?`.
        spec_said(Arguments::None, spec_reason(), seq![b'-', b'?']) == spec_slip(
            MistakeKind::UnknownFlag,
            1,
            2,
        ),
        // `-_- a`.
        spec_said(spec_people(), spec_reason(), seq![b'-', b'_', b'-', b' ', b'a']) == spec_slip(
            MistakeKind::UnknownFlag,
            1,
            2,
        ),
{
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'n', b'x'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::UnknownFlag, 2, 3)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'n', 0xc3u8, 0xa9u8],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::UnknownFlag, 2, 4)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, spec_reason()),
        seq![b'-', b'?'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::UnknownFlag, 1, 2)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'_', b'-', b' ', b'a'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::UnknownFlag, 1, 2)) by (compute_only);
}

/// CL-3, in values: a dash before a digit and a dash alone are no flags.
pub proof fn lemma_cl3_what_is_no_flag_in_values()
    ensures
// `-n -5`.

        spec_said(Arguments::None, spec_reason(), seq![b'-', b'n', b' ', b'-', b'5']) == spec_got(
            seq![spec_bare(1)],
            Seq::empty(),
            Some(3),
        ),
        // `-n - a`.
        spec_said(Arguments::None, spec_reason(), seq![b'-', b'n', b' ', b'-', b' ', b'a'])
            == spec_got(seq![spec_bare(1)], Seq::empty(), Some(3)),
        // `-5`.
        spec_said(spec_people(), Follows::Nothing, seq![b'-', b'5']) == spec_slip(
            MistakeKind::NoPlace,
            0,
            2,
        ),
{
    assert(spec_read_whole(
        spec_sample(Arguments::None, spec_reason()),
        seq![b'-', b'n', b' ', b'-', b'5'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_bare(1)], Seq::empty(), Some(3))) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, spec_reason()),
        seq![b'-', b'n', b' ', b'-', b' ', b'a'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_bare(1)], Seq::empty(), Some(3))) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), Follows::Nothing),
        seq![b'-', b'5'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::NoPlace, 0, 2)) by (compute_only);
}

/// CL-4, in values: a value behind `=`, in the next word, right behind its
/// letter and behind white space.
pub proof fn lemma_cl4_places_of_a_value_in_values()
    ensures
// `--in=a`.

        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'-', b'i', b'n', b'=', b'a'])
            == spec_got(seq![spec_valued(0, 5, 6)], Seq::empty(), None),
        // `--in a`.
        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'-', b'i', b'n', b' ', b'a'])
            == spec_got(seq![spec_valued(0, 5, 6)], Seq::empty(), None),
        // `-ia`.
        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'i', b'a']) == spec_got(
            seq![spec_valued(0, 2, 3)],
            Seq::empty(),
            None,
        ),
        // `-i a`.
        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'i', b' ', b'a']) == spec_got(
            seq![spec_valued(0, 3, 4)],
            Seq::empty(),
            None,
        ),
{
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'-', b'i', b'n', b'=', b'a'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_valued(0, 5, 6)], Seq::empty(), None)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'-', b'i', b'n', b' ', b'a'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_valued(0, 5, 6)], Seq::empty(), None)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'i', b'a'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_valued(0, 2, 3)], Seq::empty(), None)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'i', b' ', b'a'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_valued(0, 3, 4)], Seq::empty(), None)) by (compute_only);
}

/// CL-4, in values: an empty value, none, and one for a flag that takes none.
pub proof fn lemma_cl4_no_value_in_values()
    ensures
// `--in=`.

        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'-', b'i', b'n', b'='])
            == spec_got(seq![spec_valued(0, 5, 5)], Seq::empty(), None),
        // `--in `.
        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'-', b'i', b'n', b' '])
            == spec_slip(MistakeKind::MissingValue { flag: 0 }, 0, 4),
        // `-n --in`.
        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'n', b' ', b'-', b'-', b'i', b'n'])
            == spec_slip(MistakeKind::MissingValue { flag: 0 }, 3, 7),
        // `--dry-run=a`.
        spec_said(
            Arguments::None,
            Follows::Nothing,
            seq![b'-', b'-', b'd', b'r', b'y', b'-', b'r', b'u', b'n', b'=', b'a'],
        ) == spec_slip(MistakeKind::UnwantedValue { flag: 1 }, 0, 9),
{
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'-', b'i', b'n', b'='],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_valued(0, 5, 5)], Seq::empty(), None)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'-', b'i', b'n', b' '],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::MissingValue { flag: 0 }, 0, 4)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'n', b' ', b'-', b'-', b'i', b'n'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::MissingValue { flag: 0 }, 3, 7)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'-', b'd', b'r', b'y', b'-', b'r', b'u', b'n', b'=', b'a'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::UnwantedValue { flag: 1 }, 0, 9)) by (compute_only);
}

/// CL-4, in values: a value that is a mention, behind `=`, right behind a
/// letter, and in the next word, where its text looks like a quotation.
pub proof fn lemma_cl4_mentions_in_values()
    ensures
// `--in=#a b`, with a mention at `#a b`.

        spec_read(
            spec_sample(Arguments::None, Follows::Nothing),
            seq![b'-', b'-', b'i', b'n', b'=', b'#', b'a', b' ', b'b'],
            0,
            seq![Mention { start: 5, end: 9 }],
        ) == spec_got(
            seq![
                Given { flag: 0, value: Some(Span { start: 5, end: 9, holds: Holds::Mention(0) }) },
            ],
            Seq::empty(),
            None,
        ),
        // `-i#a b`, with a mention at `#a b`.
        spec_read(
            spec_sample(Arguments::None, Follows::Nothing),
            seq![b'-', b'i', b'#', b'a', b' ', b'b'],
            0,
            seq![Mention { start: 2, end: 6 }],
        ) == spec_got(
            seq![
                Given { flag: 0, value: Some(Span { start: 2, end: 6, holds: Holds::Mention(0) }) },
            ],
            Seq::empty(),
            None,
        ),
        // `--in "a" b`, with a mention at `"a" b`.
        spec_read(
            spec_sample(Arguments::None, Follows::Nothing),
            seq![b'-', b'-', b'i', b'n', b' ', b'"', b'a', b'"', b' ', b'b'],
            0,
            seq![Mention { start: 5, end: 10 }],
        ) == spec_got(
            seq![
                Given {
                    flag: 0,
                    value: Some(Span { start: 5, end: 10, holds: Holds::Mention(0) }),
                },
            ],
            Seq::empty(),
            None,
        ),
{
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'-', b'i', b'n', b'=', b'#', b'a', b' ', b'b'],
        0,
        seq![Mention { start: 5, end: 9 }],
    ) == spec_got(
        seq![Given { flag: 0, value: Some(Span { start: 5, end: 9, holds: Holds::Mention(0) }) }],
        Seq::empty(),
        None,
    )) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'i', b'#', b'a', b' ', b'b'],
        0,
        seq![Mention { start: 2, end: 6 }],
    ) == spec_got(
        seq![Given { flag: 0, value: Some(Span { start: 2, end: 6, holds: Holds::Mention(0) }) }],
        Seq::empty(),
        None,
    )) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'-', b'i', b'n', b' ', b'"', b'a', b'"', b' ', b'b'],
        0,
        seq![Mention { start: 5, end: 10 }],
    ) == spec_got(
        seq![Given { flag: 0, value: Some(Span { start: 5, end: 10, holds: Holds::Mention(0) }) }],
        Seq::empty(),
        None,
    )) by (compute_only);
}

/// CL-5, in values: a value in either quotation mark, right behind its letter
/// and as a word of its own.
pub proof fn lemma_cl5_marks_in_values()
    ensures
// `-r"a b"`.

        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'r', b'"', b'a', b' ', b'b', b'"'])
            == spec_got(seq![spec_valued(2, 2, 7)], Seq::empty(), None),
        // `-r 'a "b'`.
        spec_said(
            Arguments::None,
            Follows::Nothing,
            seq![b'-', b'r', b' ', b'\'', b'a', b' ', b'"', b'b', b'\''],
        ) == spec_got(seq![spec_valued(2, 3, 9)], Seq::empty(), None),
{
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'r', b'"', b'a', b' ', b'b', b'"'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_valued(2, 2, 7)], Seq::empty(), None)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'r', b' ', b'\'', b'a', b' ', b'"', b'b', b'\''],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_valued(2, 3, 9)], Seq::empty(), None)) by (compute_only);
}

/// CL-5, in values: an escaped mark in a quotation, and a mark in the middle of
/// a word.
pub proof fn lemma_cl5_marks_as_text_in_values()
    ensures
// `-r"a\"b"`.

        spec_said(
            Arguments::None,
            Follows::Nothing,
            seq![b'-', b'r', b'"', b'a', b'\\', b'"', b'b', b'"'],
        ) == spec_got(seq![spec_valued(2, 2, 8)], Seq::empty(), None),
        // `-rdon't`.
        spec_said(
            Arguments::None,
            Follows::Nothing,
            seq![b'-', b'r', b'd', b'o', b'n', b'\'', b't'],
        ) == spec_got(seq![spec_valued(2, 2, 7)], Seq::empty(), None),
{
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'r', b'"', b'a', b'\\', b'"', b'b', b'"'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_valued(2, 2, 8)], Seq::empty(), None)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'r', b'd', b'o', b'n', b'\'', b't'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_valued(2, 2, 7)], Seq::empty(), None)) by (compute_only);
}

/// CL-5, in values: an open quotation, something right behind one, and a
/// mention in one whose name holds the mark.
pub proof fn lemma_cl5_broken_marks_in_values()
    ensures
// `-r"a b`.

        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'r', b'"', b'a', b' ', b'b'])
            == spec_slip(MistakeKind::UnclosedQuote { flag: 2 }, 2, 6),
        // `-r"a"b`.
        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'r', b'"', b'a', b'"', b'b'])
            == spec_slip(MistakeKind::TextBehindQuote { flag: 2 }, 5, 6),
        // `-r'@o'b a'`, with a mention at `@o'b`.
        spec_read(
            spec_sample(Arguments::None, Follows::Nothing),
            seq![b'-', b'r', b'\'', b'@', b'o', b'\'', b'b', b' ', b'a', b'\''],
            0,
            seq![Mention { start: 3, end: 7 }],
        ) == spec_got(
            seq![Given { flag: 2, value: Some(Span { start: 2, end: 10, holds: Holds::Mixed }) }],
            Seq::empty(),
            None,
        ),
{
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'r', b'"', b'a', b' ', b'b'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::UnclosedQuote { flag: 2 }, 2, 6)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'r', b'"', b'a', b'"', b'b'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::TextBehindQuote { flag: 2 }, 5, 6)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'r', b'\'', b'@', b'o', b'\'', b'b', b' ', b'a', b'\''],
        0,
        seq![Mention { start: 3, end: 7 }],
    ) == spec_got(
        seq![Given { flag: 2, value: Some(Span { start: 2, end: 10, holds: Holds::Mixed }) }],
        Seq::empty(),
        None,
    )) by (compute_only);
}

/// CL-6, in values: flags among the arguments, both signs of a room, and a word
/// that has no place.
pub proof fn lemma_cl6_arguments_in_values()
    ensures
// `@a -n @b`.

        spec_said(
            spec_people(),
            Follows::Nothing,
            seq![b'@', b'a', b' ', b'-', b'n', b' ', b'@', b'b'],
        ) == spec_got(seq![spec_bare(1)], seq![spec_plain(0, 2), spec_plain(6, 8)], None),
        // `#a !b`.
        spec_said(
            Arguments::Rooms { least: 0, most: None },
            Follows::Nothing,
            seq![b'#', b'a', b' ', b'!', b'b'],
        ) == spec_got(Seq::empty(), seq![spec_plain(0, 2), spec_plain(3, 5)], None),
        // `@a #b`.
        spec_said(spec_people(), Follows::Nothing, seq![b'@', b'a', b' ', b'#', b'b']) == spec_slip(
            MistakeKind::NoPlace,
            3,
            5,
        ),
{
    assert(spec_read_whole(
        spec_sample(spec_people(), Follows::Nothing),
        seq![b'@', b'a', b' ', b'-', b'n', b' ', b'@', b'b'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_bare(1)], seq![spec_plain(0, 2), spec_plain(6, 8)], None))
        by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::Rooms { least: 0, most: None }, Follows::Nothing),
        seq![b'#', b'a', b' ', b'!', b'b'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), seq![spec_plain(0, 2), spec_plain(3, 5)], None)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), Follows::Nothing),
        seq![b'@', b'a', b' ', b'#', b'b'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::NoPlace, 3, 5)) by (compute_only);
}

/// CL-6 and CL-7, in values: `*` as the first person, before and behind a flag
/// and before somebody else (D466); and as text: behind somebody, behind
/// `--`, as a part of a word, by a mention's name, and where the command takes
/// no person.
pub proof fn lemma_cl6_everybody_in_values()
    ensures
// `* --red`.

        spec_said(spec_people(), spec_reason(), seq![b'*', b' ', b'-', b'-', b'r', b'e', b'd'])
            == spec_got(seq![spec_bare(3)], seq![spec_plain(0, 1)], None),
        // `--red *`.
        spec_said(spec_people(), spec_reason(), seq![b'-', b'-', b'r', b'e', b'd', b' ', b'*'])
            == spec_got(seq![spec_bare(3)], seq![spec_plain(6, 7)], None),
        // `* @a`.
        spec_said(spec_people(), spec_reason(), seq![b'*', b' ', b'@', b'a']) == spec_got(
            Seq::empty(),
            seq![spec_plain(0, 1), spec_plain(2, 4)],
            None,
        ),
        // `@a:b * x`.
        spec_said(
            spec_people(),
            spec_reason(),
            seq![b'@', b'a', b':', b'b', b' ', b'*', b' ', b'x'],
        ) == spec_got(Seq::empty(), seq![spec_plain(0, 4)], Some(5)),
        // `* *`, of which the second starts the reason.
        spec_said(spec_people(), spec_reason(), seq![b'*', b' ', b'*']) == spec_got(
            Seq::empty(),
            seq![spec_plain(0, 1)],
            Some(2),
        ),
        // `-- *`.
        spec_said(spec_people(), spec_reason(), seq![b'-', b'-', b' ', b'*']) == spec_got(
            Seq::empty(),
            Seq::empty(),
            Some(3),
        ),
        // `** x`.
        spec_said(spec_people(), spec_reason(), seq![b'*', b'*', b' ', b'x']) == spec_got(
            Seq::empty(),
            Seq::empty(),
            Some(0),
        ),
        // `*:b`.
        spec_said(spec_people(), spec_reason(), seq![b'*', b':', b'b']) == spec_got(
            Seq::empty(),
            Seq::empty(),
            Some(0),
        ),
        // `@a *`, behind somebody, where nothing may follow.
        spec_said(spec_people(), Follows::Nothing, seq![b'@', b'a', b' ', b'*']) == spec_slip(
            MistakeKind::NoPlace,
            3,
            4,
        ),
        // `*`, for a command without arguments.
        spec_said(Arguments::None, spec_message(), seq![b'*']) == spec_got(
            Seq::empty(),
            Seq::empty(),
            Some(0),
        ),
        // `*`, for a command on rooms.
        spec_said(Arguments::Rooms { least: 0, most: None }, Follows::Nothing, seq![b'*'])
            == spec_slip(MistakeKind::NoPlace, 0, 1),
        // `*`, for a command that takes no person.
        spec_said(Arguments::People { least: 0, most: Some(0) }, spec_message(), seq![b'*'])
            == spec_got(Seq::empty(), Seq::empty(), Some(0)),
        // `*`, with a mention there.
        spec_read(
            spec_sample(spec_people(), spec_reason()),
            seq![b'*'],
            0,
            seq![Mention { start: 0, end: 1 }],
        ) == spec_got(Seq::empty(), Seq::empty(), Some(0)),
{
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'*', b' ', b'-', b'-', b'r', b'e', b'd'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_bare(3)], seq![spec_plain(0, 1)], None)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'-', b'r', b'e', b'd', b' ', b'*'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_bare(3)], seq![spec_plain(6, 7)], None)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'*', b' ', b'@', b'a'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), seq![spec_plain(0, 1), spec_plain(2, 4)], None)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b':', b'b', b' ', b'*', b' ', b'x'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), seq![spec_plain(0, 4)], Some(5))) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'*', b' ', b'*'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), seq![spec_plain(0, 1)], Some(2))) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'-', b' ', b'*'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), Seq::empty(), Some(3))) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'*', b'*', b' ', b'x'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), Seq::empty(), Some(0))) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'*', b':', b'b'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), Seq::empty(), Some(0))) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), Follows::Nothing),
        seq![b'@', b'a', b' ', b'*'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::NoPlace, 3, 4)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, spec_message()),
        seq![b'*'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), Seq::empty(), Some(0))) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::Rooms { least: 0, most: None }, Follows::Nothing),
        seq![b'*'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::NoPlace, 0, 1)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::People { least: 0, most: Some(0) }, spec_message()),
        seq![b'*'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), Seq::empty(), Some(0))) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'*'],
        0,
        seq![Mention { start: 0, end: 1 }],
    ) == spec_got(Seq::empty(), Seq::empty(), Some(0))) by (compute_only);
}

/// CL-6, in values: one argument too many, and the same behind `--`, where it
/// starts the message or has no place.
pub proof fn lemma_cl6_too_many_in_values()
    ensures
// `@a @b`.

        spec_said(
            Arguments::People { least: 0, most: Some(1) },
            spec_message(),
            seq![b'@', b'a', b' ', b'@', b'b'],
        ) == spec_slip(MistakeKind::TooMany, 3, 5),
        // `@a -- @b`.
        spec_said(
            Arguments::People { least: 0, most: Some(1) },
            spec_message(),
            seq![b'@', b'a', b' ', b'-', b'-', b' ', b'@', b'b'],
        ) == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(6)),
        // `@a -- @b`.
        spec_said(
            Arguments::People { least: 0, most: Some(1) },
            Follows::Nothing,
            seq![b'@', b'a', b' ', b'-', b'-', b' ', b'@', b'b'],
        ) == spec_slip(MistakeKind::NoPlace, 6, 8),
{
    assert(spec_read_whole(
        spec_sample(Arguments::People { least: 0, most: Some(1) }, spec_message()),
        seq![b'@', b'a', b' ', b'@', b'b'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::TooMany, 3, 5)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::People { least: 0, most: Some(1) }, spec_message()),
        seq![b'@', b'a', b' ', b'-', b'-', b' ', b'@', b'b'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(6))) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::People { least: 0, most: Some(1) }, Follows::Nothing),
        seq![b'@', b'a', b' ', b'-', b'-', b' ', b'@', b'b'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::NoPlace, 6, 8)) by (compute_only);
}

/// CL-6, in values: `--` ends the arguments too, and what stands behind it is
/// one text.
pub proof fn lemma_cl6_two_dashes_in_values()
    ensures
// `-- @a @b x`.

        spec_said(
            spec_people(),
            spec_reason(),
            seq![b'-', b'-', b' ', b'@', b'a', b' ', b'@', b'b', b' ', b'x'],
        ) == spec_got(Seq::empty(), Seq::empty(), Some(3)),
        // `-- @a`.
        spec_said(spec_people(), Follows::Nothing, seq![b'-', b'-', b' ', b'@', b'a']) == spec_slip(
            MistakeKind::NoPlace,
            3,
            5,
        ),
        // `@a --`.
        spec_said(spec_people(), Follows::Nothing, seq![b'@', b'a', b' ', b'-', b'-']) == spec_got(
            Seq::empty(),
            seq![spec_plain(0, 2)],
            None,
        ),
        // `@a -- -- b`.
        spec_said(
            spec_people(),
            spec_reason(),
            seq![b'@', b'a', b' ', b'-', b'-', b' ', b'-', b'-', b' ', b'b'],
        ) == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(6)),
{
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'-', b' ', b'@', b'a', b' ', b'@', b'b', b' ', b'x'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), Seq::empty(), Some(3))) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), Follows::Nothing),
        seq![b'-', b'-', b' ', b'@', b'a'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::NoPlace, 3, 5)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), Follows::Nothing),
        seq![b'@', b'a', b' ', b'-', b'-'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), seq![spec_plain(0, 2)], None)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'-', b'-', b' ', b'-', b'-', b' ', b'b'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(6))) by (compute_only);
}

/// CL-7, in values: a message starts at its first word and is not looked at,
/// behind a flag or without one.
pub proof fn lemma_cl7_messages_in_values()
    ensures
// `  a --x "b `.

        spec_said(
            Arguments::None,
            spec_message(),
            seq![b' ', b' ', b'a', b' ', b'-', b'-', b'x', b' ', b'"', b'b', b' '],
        ) == spec_got(Seq::empty(), Seq::empty(), Some(2)),
        // `-n a`.
        spec_said(Arguments::None, spec_message(), seq![b'-', b'n', b' ', b'a']) == spec_got(
            seq![spec_bare(1)],
            Seq::empty(),
            Some(3),
        ),
        // `-- --x`.
        spec_said(Arguments::None, spec_message(), seq![b'-', b'-', b' ', b'-', b'-', b'x'])
            == spec_got(Seq::empty(), Seq::empty(), Some(3)),
        // `@a`.
        spec_said(Arguments::None, spec_message(), seq![b'@', b'a']) == spec_got(
            Seq::empty(),
            Seq::empty(),
            Some(0),
        ),
{
    assert(spec_read_whole(
        spec_sample(Arguments::None, spec_message()),
        seq![b' ', b' ', b'a', b' ', b'-', b'-', b'x', b' ', b'"', b'b', b' '],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), Seq::empty(), Some(2))) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, spec_message()),
        seq![b'-', b'n', b' ', b'a'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_bare(1)], Seq::empty(), Some(3))) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, spec_message()),
        seq![b'-', b'-', b' ', b'-', b'-', b'x'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), Seq::empty(), Some(3))) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, spec_message()),
        seq![b'@', b'a'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), Seq::empty(), Some(0))) by (compute_only);
}

/// CL-7, in values: a command without flags and arguments that takes a message
/// reads neither, not even `--`; one that takes a reason does.
pub proof fn lemma_cl7_messages_alone_in_values()
    ensures
// `-_- a`.

        spec_read(
            TableModel { flags: Seq::empty(), arguments: Arguments::None, follows: spec_message() },
            seq![b'-', b'_', b'-', b' ', b'a'],
            0,
            Seq::empty(),
        ) == spec_got(Seq::empty(), Seq::empty(), Some(0)),
        // ` -- a`.
        spec_read(
            TableModel { flags: Seq::empty(), arguments: Arguments::None, follows: spec_message() },
            seq![b' ', b'-', b'-', b' ', b'a'],
            0,
            Seq::empty(),
        ) == spec_got(Seq::empty(), Seq::empty(), Some(1)),
        // `-x`.
        spec_read(
            TableModel {
                flags: Seq::empty(),
                arguments: Arguments::None,
                follows: Follows::Reason { needed: false, flag: None },
            },
            seq![b'-', b'x'],
            0,
            Seq::empty(),
        ) == spec_slip(MistakeKind::UnknownFlag, 1, 2),
{
    assert(spec_read_whole(
        TableModel { flags: Seq::empty(), arguments: Arguments::None, follows: spec_message() },
        seq![b'-', b'_', b'-', b' ', b'a'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), Seq::empty(), Some(0))) by (compute_only);
    assert(spec_read_whole(
        TableModel { flags: Seq::empty(), arguments: Arguments::None, follows: spec_message() },
        seq![b' ', b'-', b'-', b' ', b'a'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), Seq::empty(), Some(1))) by (compute_only);
    assert(spec_read_whole(
        TableModel {
            flags: Seq::empty(),
            arguments: Arguments::None,
            follows: Follows::Reason { needed: false, flag: None },
        },
        seq![b'-', b'x'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::UnknownFlag, 1, 2)) by (compute_only);
}

/// CL-7, in values: a reason behind the arguments, with a sign in it, and with
/// an open mark.
pub proof fn lemma_cl7_reasons_in_values()
    ensures
// `@a b @c`.

        spec_said(spec_people(), spec_reason(), seq![b'@', b'a', b' ', b'b', b' ', b'@', b'c'])
            == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(3)),
        // `@a 'b`.
        spec_said(spec_people(), spec_reason(), seq![b'@', b'a', b' ', b'\'', b'b']) == spec_got(
            Seq::empty(),
            seq![spec_plain(0, 2)],
            Some(3),
        ),
{
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'b', b' ', b'@', b'c'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(3))) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'\'', b'b'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(3))) by (compute_only);
}

/// CL-7, in values: what stands behind `--` and in a quotation is not looked
/// at.
pub proof fn lemma_cl7_reasons_not_looked_at_in_values()
    ensures
// `@a -- b --x`.

        spec_said(
            spec_people(),
            spec_reason(),
            seq![b'@', b'a', b' ', b'-', b'-', b' ', b'b', b' ', b'-', b'-', b'x'],
        ) == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(6)),
        // `@a "b --x"`.
        spec_said(
            spec_people(),
            spec_reason(),
            seq![b'@', b'a', b' ', b'"', b'b', b' ', b'-', b'-', b'x', b'"'],
        ) == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(3)),
{
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'-', b'-', b' ', b'b', b' ', b'-', b'-', b'x'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(6))) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'"', b'b', b' ', b'-', b'-', b'x', b'"'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(3))) by (compute_only);
}

/// CL-8, in values: D460's `--reason --dry-run` gives no reason, and
/// `--reason=--dry-run` says it.
pub proof fn lemma_cl8_values_that_look_like_flags_in_values()
    ensures
// `--reason --dry-run`.

        spec_said(
            Arguments::None,
            Follows::Nothing,
            seq![
                b'-',
                b'-',
                b'r',
                b'e',
                b'a',
                b's',
                b'o',
                b'n',
                b' ',
                b'-',
                b'-',
                b'd',
                b'r',
                b'y',
                b'-',
                b'r',
                b'u',
                b'n',
            ],
        ) == spec_slip(MistakeKind::DashValue { flag: 2 }, 9, 18),
        // `--reason=--dry-run`.
        spec_said(
            Arguments::None,
            Follows::Nothing,
            seq![
                b'-',
                b'-',
                b'r',
                b'e',
                b'a',
                b's',
                b'o',
                b'n',
                b'=',
                b'-',
                b'-',
                b'd',
                b'r',
                b'y',
                b'-',
                b'r',
                b'u',
                b'n',
            ],
        ) == spec_got(seq![spec_valued(2, 9, 18)], Seq::empty(), None),
{
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![
            b'-',
            b'-',
            b'r',
            b'e',
            b'a',
            b's',
            b'o',
            b'n',
            b' ',
            b'-',
            b'-',
            b'd',
            b'r',
            b'y',
            b'-',
            b'r',
            b'u',
            b'n',
        ],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::DashValue { flag: 2 }, 9, 18)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![
            b'-',
            b'-',
            b'r',
            b'e',
            b'a',
            b's',
            b'o',
            b'n',
            b'=',
            b'-',
            b'-',
            b'd',
            b'r',
            b'y',
            b'-',
            b'r',
            b'u',
            b'n',
        ],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_valued(2, 9, 18)], Seq::empty(), None)) by (compute_only);
}

/// CL-8, in values: any dash before a value in a word of its own is refused,
/// and a quotation says it.
pub proof fn lemma_cl8_values_with_a_dash_in_values()
    ensures
// `-r -5`.

        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'r', b' ', b'-', b'5'])
            == spec_slip(MistakeKind::DashValue { flag: 2 }, 3, 5),
        // `-r "-5"`.
        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'r', b' ', b'"', b'-', b'5', b'"'])
            == spec_got(seq![spec_valued(2, 3, 7)], Seq::empty(), None),
{
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'r', b' ', b'-', b'5'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::DashValue { flag: 2 }, 3, 5)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'r', b' ', b'"', b'-', b'5', b'"'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_valued(2, 3, 7)], Seq::empty(), None)) by (compute_only);
}

/// CL-8, in values: a longer dash before a value, and a flag behind another
/// kind of white space in one, outside a quotation and in one.
pub proof fn lemma_cl8_values_with_other_dashes_in_values()
    ensures
// `-r —n`.

        spec_said(
            Arguments::None,
            Follows::Nothing,
            seq![b'-', b'r', b' ', 0xe2u8, 0x80u8, 0x94u8, b'n'],
        ) == spec_slip(MistakeKind::DashValue { flag: 2 }, 3, 7),
        // `-ra\u{3000}-n`.
        spec_said(
            Arguments::None,
            Follows::Nothing,
            seq![b'-', b'r', b'a', 0xe3u8, 0x80u8, 0x80u8, b'-', b'n'],
        ) == spec_slip(MistakeKind::DashValue { flag: 2 }, 6, 8),
        // `-r"a\u{3000}-n"`.
        spec_said(
            Arguments::None,
            Follows::Nothing,
            seq![b'-', b'r', b'"', b'a', 0xe3u8, 0x80u8, 0x80u8, b'-', b'n', b'"'],
        ) == spec_got(seq![spec_valued(2, 2, 10)], Seq::empty(), None),
        // `-r —`.
        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'r', b' ', 0xe2u8, 0x80u8, 0x94u8])
            == spec_got(seq![spec_valued(2, 3, 6)], Seq::empty(), None),
{
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'r', b' ', 0xe2u8, 0x80u8, 0x94u8, b'n'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::DashValue { flag: 2 }, 3, 7)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'r', b'a', 0xe3u8, 0x80u8, 0x80u8, b'-', b'n'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::DashValue { flag: 2 }, 6, 8)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'r', b'"', b'a', 0xe3u8, 0x80u8, 0x80u8, b'-', b'n', b'"'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_valued(2, 2, 10)], Seq::empty(), None)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'r', b' ', 0xe2u8, 0x80u8, 0x94u8],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_valued(2, 3, 6)], Seq::empty(), None)) by (compute_only);
}

/// CL-8, in values: `@a b --dry-run` bans nobody, and neither do a letter and
/// `--` in a reason; a dash with a digit, one alone and one in a word are text.
pub proof fn lemma_cl8_flags_in_a_reason_in_values()
    ensures
// `@a b --dry-run`.

        spec_said(
            spec_people(),
            spec_reason(),
            seq![
                b'@',
                b'a',
                b' ',
                b'b',
                b' ',
                b'-',
                b'-',
                b'd',
                b'r',
                b'y',
                b'-',
                b'r',
                b'u',
                b'n',
            ],
        ) == spec_slip(MistakeKind::FlagInReason, 5, 14),
        // `@a b -n`.
        spec_said(spec_people(), spec_reason(), seq![b'@', b'a', b' ', b'b', b' ', b'-', b'n'])
            == spec_slip(MistakeKind::FlagInReason, 5, 7),
        // `@a b --`.
        spec_said(spec_people(), spec_reason(), seq![b'@', b'a', b' ', b'b', b' ', b'-', b'-'])
            == spec_slip(MistakeKind::FlagInReason, 5, 7),
        // `@a b -5 - c-d`.
        spec_said(
            spec_people(),
            spec_reason(),
            seq![b'@', b'a', b' ', b'b', b' ', b'-', b'5', b' ', b'-', b' ', b'c', b'-', b'd'],
        ) == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(3)),
{
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'b', b' ', b'-', b'-', b'd', b'r', b'y', b'-', b'r', b'u', b'n'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::FlagInReason, 5, 14)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'b', b' ', b'-', b'n'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::FlagInReason, 5, 7)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'b', b' ', b'-', b'-'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::FlagInReason, 5, 7)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'b', b' ', b'-', b'5', b' ', b'-', b' ', b'c', b'-', b'd'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(3))) by (compute_only);
}

/// CL-8, in values: a quotation that something stands right behind, and one
/// that is open, hide no flag; and `-?` in a reason is text.
pub proof fn lemma_cl8_quotations_in_a_reason_in_values()
    ensures
// `@a "b -n"c`.

        spec_said(
            spec_people(),
            spec_reason(),
            seq![b'@', b'a', b' ', b'"', b'b', b' ', b'-', b'n', b'"', b'c'],
        ) == spec_slip(MistakeKind::FlagInReason, 6, 10),
        // `@a 'b -n`.
        spec_said(
            spec_people(),
            spec_reason(),
            seq![b'@', b'a', b' ', b'\'', b'b', b' ', b'-', b'n'],
        ) == spec_slip(MistakeKind::FlagInReason, 6, 8),
        // `@a b -?`.
        spec_said(spec_people(), spec_reason(), seq![b'@', b'a', b' ', b'b', b' ', b'-', b'?'])
            == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(3)),
{
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'"', b'b', b' ', b'-', b'n', b'"', b'c'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::FlagInReason, 6, 10)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'\'', b'b', b' ', b'-', b'n'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::FlagInReason, 6, 8)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'b', b' ', b'-', b'?'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(3))) by (compute_only);
}

/// CL-8, in values: a dash made longer before a letter, at the start of a
/// reason, and before a `-` is a flag there.
pub proof fn lemma_cl8_other_dashes_in_a_reason_in_values()
    ensures
// `@a —n`.

        spec_said(
            spec_people(),
            spec_reason(),
            seq![b'@', b'a', b' ', 0xe2u8, 0x80u8, 0x94u8, b'n'],
        ) == spec_slip(MistakeKind::FlagInReason, 3, 7),
        // `@a b –-n`.
        spec_said(
            spec_people(),
            spec_reason(),
            seq![b'@', b'a', b' ', b'b', b' ', 0xe2u8, 0x80u8, 0x93u8, b'-', b'n'],
        ) == spec_slip(MistakeKind::FlagInReason, 5, 10),
{
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', 0xe2u8, 0x80u8, 0x94u8, b'n'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::FlagInReason, 3, 7)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'b', b' ', 0xe2u8, 0x80u8, 0x93u8, b'-', b'n'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::FlagInReason, 5, 10)) by (compute_only);
}

/// CL-8, in values: two dashes made longer are a flag in a reason; one alone is
/// text.
pub proof fn lemma_cl8_two_other_dashes_in_a_reason_in_values()
    ensures
// `@a b −−n`.

        spec_said(
            spec_people(),
            spec_reason(),
            seq![
                b'@',
                b'a',
                b' ',
                b'b',
                b' ',
                0xe2u8,
                0x88u8,
                0x92u8,
                0xe2u8,
                0x88u8,
                0x92u8,
                b'n',
            ],
        ) == spec_slip(MistakeKind::FlagInReason, 5, 12),
        // `@a b — c`.
        spec_said(
            spec_people(),
            spec_reason(),
            seq![b'@', b'a', b' ', b'b', b' ', 0xe2u8, 0x80u8, 0x94u8, b' ', b'c'],
        ) == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(3)),
{
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'b', b' ', 0xe2u8, 0x88u8, 0x92u8, 0xe2u8, 0x88u8, 0x92u8, b'n'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::FlagInReason, 5, 12)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'b', b' ', 0xe2u8, 0x80u8, 0x94u8, b' ', b'c'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(3))) by (compute_only);
}

/// CL-8, in values: a flag behind a wide space, a no-break space and a vertical
/// tab is one in a reason; behind a letter of two bytes it is text.
pub proof fn lemma_cl8_other_spaces_in_a_reason_in_values()
    ensures
// `@a b\u{3000}-n`.

        spec_said(
            spec_people(),
            spec_reason(),
            seq![b'@', b'a', b' ', b'b', 0xe3u8, 0x80u8, 0x80u8, b'-', b'n'],
        ) == spec_slip(MistakeKind::FlagInReason, 7, 9),
        // `@a b\u{a0}—n`.
        spec_said(
            spec_people(),
            spec_reason(),
            seq![b'@', b'a', b' ', b'b', 0xc2u8, 0xa0u8, 0xe2u8, 0x80u8, 0x94u8, b'n'],
        ) == spec_slip(MistakeKind::FlagInReason, 6, 10),
        // `@a \v--`.
        spec_said(spec_people(), spec_reason(), seq![b'@', b'a', b' ', 0x0bu8, b'-', b'-'])
            == spec_slip(MistakeKind::FlagInReason, 4, 6),
        // `@a é-n`.
        spec_said(spec_people(), spec_reason(), seq![b'@', b'a', b' ', 0xc3u8, 0xa9u8, b'-', b'n'])
            == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(3)),
{
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'b', 0xe3u8, 0x80u8, 0x80u8, b'-', b'n'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::FlagInReason, 7, 9)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'b', 0xc2u8, 0xa0u8, 0xe2u8, 0x80u8, 0x94u8, b'n'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::FlagInReason, 6, 10)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', 0x0bu8, b'-', b'-'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::FlagInReason, 4, 6)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', 0xc3u8, 0xa9u8, b'-', b'n'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(3))) by (compute_only);
}

/// CL-8, in values: one flag has one value, but for a flag that takes any
/// number.
pub proof fn lemma_cl8_given_twice_in_values()
    ensures
// `-ra -rb`.

        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'r', b'a', b' ', b'-', b'r', b'b'])
            == spec_slip(MistakeKind::RepeatedFlag { flag: 2 }, 5, 6),
        // `-ia -ib`.
        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'i', b'a', b' ', b'-', b'i', b'b'])
            == spec_got(seq![spec_valued(0, 2, 3), spec_valued(0, 6, 7)], Seq::empty(), None),
{
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'r', b'a', b' ', b'-', b'r', b'b'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::RepeatedFlag { flag: 2 }, 5, 6)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'i', b'a', b' ', b'-', b'i', b'b'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_valued(0, 2, 3), spec_valued(0, 6, 7)], Seq::empty(), None))
        by (compute_only);
}

/// CL-8, in values: a reason by its flag and behind the arguments, also behind
/// `--`.
pub proof fn lemma_cl8_a_reason_twice_in_values()
    ensures
// `-ra @a b`.

        spec_said(
            spec_people(),
            spec_reason(),
            seq![b'-', b'r', b'a', b' ', b'@', b'a', b' ', b'b'],
        ) == spec_slip(MistakeKind::ReasonTwice { flag: 2 }, 7, 8),
        // `-ra -- b`.
        spec_said(
            spec_people(),
            spec_reason(),
            seq![b'-', b'r', b'a', b' ', b'-', b'-', b' ', b'b'],
        ) == spec_slip(MistakeKind::ReasonTwice { flag: 2 }, 7, 8),
{
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'r', b'a', b' ', b'@', b'a', b' ', b'b'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::ReasonTwice { flag: 2 }, 7, 8)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'r', b'a', b' ', b'-', b'-', b' ', b'b'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::ReasonTwice { flag: 2 }, 7, 8)) by (compute_only);
}

/// CL-8, in values: a flag and a reason, or a message, where the table does not
/// say that the flag gives it.
pub proof fn lemma_cl8_a_flag_beside_a_reason_in_values()
    ensures
// `-ra b`.

        spec_said(
            spec_people(),
            Follows::Reason { needed: false, flag: None },
            seq![b'-', b'r', b'a', b' ', b'b'],
        ) == spec_got(seq![spec_valued(2, 2, 3)], Seq::empty(), Some(4)),
        // `-ra b`.
        spec_said(spec_people(), spec_message(), seq![b'-', b'r', b'a', b' ', b'b']) == spec_got(
            seq![spec_valued(2, 2, 3)],
            Seq::empty(),
            Some(4),
        ),
{
    assert(spec_read_whole(
        spec_sample(spec_people(), Follows::Reason { needed: false, flag: None }),
        seq![b'-', b'r', b'a', b' ', b'b'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_valued(2, 2, 3)], Seq::empty(), Some(4))) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_message()),
        seq![b'-', b'r', b'a', b' ', b'b'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_valued(2, 2, 3)], Seq::empty(), Some(4))) by (compute_only);
}

/// CL-9, in values: of two mistakes the one further left is the answer.
pub proof fn lemma_cl9_the_first_mistake_in_values()
    ensures
// `--x a`.

        spec_said(Arguments::None, Follows::Nothing, seq![b'-', b'-', b'x', b' ', b'a'])
            == spec_slip(MistakeKind::UnknownFlag, 0, 3),
        // `a --x`.
        spec_said(Arguments::None, Follows::Nothing, seq![b'a', b' ', b'-', b'-', b'x'])
            == spec_slip(MistakeKind::NoPlace, 0, 1),
        // `-ra -r --x`.
        spec_said(
            Arguments::None,
            Follows::Nothing,
            seq![b'-', b'r', b'a', b' ', b'-', b'r', b' ', b'-', b'-', b'x'],
        ) == spec_slip(MistakeKind::RepeatedFlag { flag: 2 }, 5, 6),
        // `@a b -n --x`.
        spec_said(
            spec_people(),
            spec_reason(),
            seq![b'@', b'a', b' ', b'b', b' ', b'-', b'n', b' ', b'-', b'-', b'x'],
        ) == spec_slip(MistakeKind::FlagInReason, 5, 7),
{
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'-', b'x', b' ', b'a'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::UnknownFlag, 0, 3)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'a', b' ', b'-', b'-', b'x'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::NoPlace, 0, 1)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::None, Follows::Nothing),
        seq![b'-', b'r', b'a', b' ', b'-', b'r', b' ', b'-', b'-', b'x'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::RepeatedFlag { flag: 2 }, 5, 6)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'b', b' ', b'-', b'n', b' ', b'-', b'-', b'x'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::FlagInReason, 5, 7)) by (compute_only);
}

/// CL-21, in values: fewer arguments than needed, as many, and none, where
/// another mistake is the answer and where the message is missing too.
pub proof fn lemma_cl21_arguments_in_values()
    ensures
// `@a`.

        spec_said(Arguments::People { least: 2, most: None }, Follows::Nothing, seq![b'@', b'a'])
            == spec_slip(MistakeKind::MissingArguments, 2, 2),
        // `@a @b`.
        spec_said(
            Arguments::People { least: 2, most: None },
            Follows::Nothing,
            seq![b'@', b'a', b' ', b'@', b'b'],
        ) == spec_got(Seq::empty(), seq![spec_plain(0, 2), spec_plain(3, 5)], None),
        // `--x`.
        spec_said(
            Arguments::People { least: 1, most: None },
            Follows::Nothing,
            seq![b'-', b'-', b'x'],
        ) == spec_slip(MistakeKind::UnknownFlag, 0, 3),
        // `-n `.
        spec_said(
            Arguments::Rooms { least: 1, most: None },
            Follows::Message { needed: true },
            seq![b'-', b'n', b' '],
        ) == spec_slip(MistakeKind::MissingArguments, 3, 3),
{
    assert(spec_read_whole(
        spec_sample(Arguments::People { least: 2, most: None }, Follows::Nothing),
        seq![b'@', b'a'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::MissingArguments, 2, 2)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::People { least: 2, most: None }, Follows::Nothing),
        seq![b'@', b'a', b' ', b'@', b'b'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), seq![spec_plain(0, 2), spec_plain(3, 5)], None)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::People { least: 1, most: None }, Follows::Nothing),
        seq![b'-', b'-', b'x'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::UnknownFlag, 0, 3)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::Rooms { least: 1, most: None }, Follows::Message { needed: true }),
        seq![b'-', b'n', b' '],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::MissingArguments, 3, 3)) by (compute_only);
}

/// CL-21, in values: a message and a reason that are needed, and a reason that
/// its flag gives.
pub proof fn lemma_cl21_messages_and_reasons_in_values()
    ensures
// `@a --`.

        spec_said(
            Arguments::People { least: 1, most: None },
            Follows::Message { needed: true },
            seq![b'@', b'a', b' ', b'-', b'-'],
        ) == spec_slip(MistakeKind::MissingMessage, 5, 5),
        // `@a b`.
        spec_said(
            Arguments::People { least: 1, most: None },
            Follows::Message { needed: true },
            seq![b'@', b'a', b' ', b'b'],
        ) == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(3)),
        // `@a`.
        spec_said(spec_people(), Follows::Reason { needed: true, flag: Some(2) }, seq![b'@', b'a'])
            == spec_slip(MistakeKind::MissingReason, 2, 2),
        // `-ra`.
        spec_said(
            spec_people(),
            Follows::Reason { needed: true, flag: Some(2) },
            seq![b'-', b'r', b'a'],
        ) == spec_got(seq![spec_valued(2, 2, 3)], Seq::empty(), None),
{
    assert(spec_read_whole(
        spec_sample(Arguments::People { least: 1, most: None }, Follows::Message { needed: true }),
        seq![b'@', b'a', b' ', b'-', b'-'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::MissingMessage, 5, 5)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(Arguments::People { least: 1, most: None }, Follows::Message { needed: true }),
        seq![b'@', b'a', b' ', b'b'],
        0,
        Seq::empty(),
    ) == spec_got(Seq::empty(), seq![spec_plain(0, 2)], Some(3))) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), Follows::Reason { needed: true, flag: Some(2) }),
        seq![b'@', b'a'],
        0,
        Seq::empty(),
    ) == spec_slip(MistakeKind::MissingReason, 2, 2)) by (compute_only);
    assert(spec_read_whole(
        spec_sample(spec_people(), Follows::Reason { needed: true, flag: Some(2) }),
        seq![b'-', b'r', b'a'],
        0,
        Seq::empty(),
    ) == spec_got(seq![spec_valued(2, 2, 3)], Seq::empty(), None)) by (compute_only);
}

/// CL-13, in values: a flag about to be typed, half typed, cut too short and
/// whole.
pub proof fn lemma_cl13_flags_in_values()
    ensures
// `-`, the caret at 1.

        spec_shown(spec_people(), spec_reason(), seq![b'-'], 1) == (SpotModel {
            place: Place::Flag { start: 0 },
            open: seq![0usize, 1usize, 2usize, 3usize],
        }),
        // `--`, the caret at 2.
        spec_shown(spec_people(), spec_reason(), seq![b'-', b'-'], 2) == (SpotModel {
            place: Place::Flag { start: 0 },
            open: seq![0usize, 1usize, 2usize, 3usize],
        }),
        // `--re`, the caret at 4.
        spec_shown(spec_people(), spec_reason(), seq![b'-', b'-', b'r', b'e'], 4) == (SpotModel {
            place: Place::Flag { start: 0 },
            open: seq![0usize, 1usize, 2usize, 3usize],
        }),
        // `--reason`, the caret at 8.
        spec_shown(
            spec_people(),
            spec_reason(),
            seq![b'-', b'-', b'r', b'e', b'a', b's', b'o', b'n'],
            8,
        ) == (SpotModel {
            place: Place::Flag { start: 0 },
            open: seq![0usize, 1usize, 2usize, 3usize],
        }),
{
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-'].take(1),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel {
        place: Place::Flag { start: 0 },
        open: seq![0usize, 1usize, 2usize, 3usize],
    })) by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'-'].take(2),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel {
        place: Place::Flag { start: 0 },
        open: seq![0usize, 1usize, 2usize, 3usize],
    })) by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'-', b'r', b'e'].take(4),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel {
        place: Place::Flag { start: 0 },
        open: seq![0usize, 1usize, 2usize, 3usize],
    })) by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'-', b'r', b'e', b'a', b's', b'o', b'n'].take(8),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel {
        place: Place::Flag { start: 0 },
        open: seq![0usize, 1usize, 2usize, 3usize],
    })) by (compute_only);
}

/// CL-13, in values: a letter whose value is still to come, one no flag has,
/// and a mention in a flag, where nothing completes.
pub proof fn lemma_cl13_letters_in_values()
    ensures
// `-nr`, the caret at 3.

        spec_shown(spec_people(), spec_reason(), seq![b'-', b'n', b'r'], 3) == (SpotModel {
            place: Place::Flag { start: 0 },
            open: seq![0usize, 1usize, 2usize, 3usize],
        }),
        // `--x`, the caret at 3.
        spec_shown(spec_people(), Follows::Nothing, seq![b'-', b'-', b'x'], 3) == (SpotModel {
            place: Place::Flag { start: 0 },
            open: seq![0usize, 1usize, 2usize, 3usize],
        }),
        // `--red`, the caret at 5, with a mention at `red`.
        spec_place_at(
            spec_sample(spec_people(), spec_reason()),
            seq![b'-', b'-', b'r', b'e', b'd'],
            0,
            seq![Mention { start: 2, end: 5 }],
            5,
        ) == (SpotModel { place: Place::Nothing, open: Seq::empty() }),
{
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'n', b'r'].take(3),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel {
        place: Place::Flag { start: 0 },
        open: seq![0usize, 1usize, 2usize, 3usize],
    })) by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), Follows::Nothing),
        seq![b'-', b'-', b'x'].take(3),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel {
        place: Place::Flag { start: 0 },
        open: seq![0usize, 1usize, 2usize, 3usize],
    })) by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'-', b'r', b'e', b'd'].take(5),
        seq![Mention { start: 2, end: 5 }],
        spec_reader(0),
    ) == (SpotModel { place: Place::Nothing, open: Seq::empty() })) by (compute_only);
}

/// CL-13, in values: a value to come, one behind `=`, one in an open quotation,
/// and one right behind its letter.
pub proof fn lemma_cl13_values_in_values()
    ensures
// `--reason `, the caret at 9.

        spec_shown(
            spec_people(),
            spec_reason(),
            seq![b'-', b'-', b'r', b'e', b'a', b's', b'o', b'n', b' '],
            9,
        ) == (SpotModel { place: Place::Value { flag: 2, start: 9 }, open: Seq::empty() }),
        // `--rea=`, the caret at 6.
        spec_shown(spec_people(), spec_reason(), seq![b'-', b'-', b'r', b'e', b'a', b'='], 6) == (
        SpotModel { place: Place::Value { flag: 2, start: 6 }, open: Seq::empty() }),
        // `--rea="a b`, the caret at 10.
        spec_shown(
            spec_people(),
            spec_reason(),
            seq![b'-', b'-', b'r', b'e', b'a', b'=', b'"', b'a', b' ', b'b'],
            10,
        ) == (SpotModel { place: Place::Value { flag: 2, start: 6 }, open: Seq::empty() }),
        // `-nra`, the caret at 4.
        spec_shown(spec_people(), spec_reason(), seq![b'-', b'n', b'r', b'a'], 4) == (SpotModel {
            place: Place::Value { flag: 2, start: 3 },
            open: Seq::empty(),
        }),
{
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'-', b'r', b'e', b'a', b's', b'o', b'n', b' '].take(9),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Value { flag: 2, start: 9 }, open: Seq::empty() }))
        by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'-', b'r', b'e', b'a', b'='].take(6),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Value { flag: 2, start: 6 }, open: Seq::empty() }))
        by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'-', b'r', b'e', b'a', b'=', b'"', b'a', b' ', b'b'].take(10),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Value { flag: 2, start: 6 }, open: Seq::empty() }))
        by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'n', b'r', b'a'].take(4),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Value { flag: 2, start: 3 }, open: Seq::empty() }))
        by (compute_only);
}

/// CL-13, in values: nothing typed, an argument, and one too many.
pub proof fn lemma_cl13_arguments_in_values()
    ensures
// ``, the caret at 0.

        spec_shown(spec_people(), spec_reason(), Seq::empty(), 0) == (SpotModel {
            place: Place::Between { argument: true },
            open: seq![0usize, 1usize, 2usize, 3usize],
        }),
        // `@a`, the caret at 1.
        spec_shown(spec_people(), spec_reason(), seq![b'@', b'a'], 1) == (SpotModel {
            place: Place::Argument { start: 0 },
            open: Seq::empty(),
        }),
        // `@a @`, the caret at 4.
        spec_shown(
            Arguments::People { least: 0, most: Some(1) },
            Follows::Nothing,
            seq![b'@', b'a', b' ', b'@'],
            4,
        ) == (SpotModel { place: Place::Nothing, open: Seq::empty() }),
{
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        Seq::empty().take(0),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel {
        place: Place::Between { argument: true },
        open: seq![0usize, 1usize, 2usize, 3usize],
    })) by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a'].take(1),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Argument { start: 0 }, open: Seq::empty() })) by (compute_only);
    assert(spec_spot_on(
        spec_sample(Arguments::People { least: 0, most: Some(1) }, Follows::Nothing),
        seq![b'@', b'a', b' ', b'@'].take(4),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Nothing, open: Seq::empty() })) by (compute_only);
}

/// CL-13, in values: behind `*` alone stands an argument, which the next byte
/// may make the reason (CL-14); and behind somebody it is the reason's.
pub proof fn lemma_cl13_everybody_in_values()
    ensures
// `*`, the caret at 1.

        spec_shown(spec_people(), spec_reason(), seq![b'*'], 1) == (SpotModel {
            place: Place::Argument { start: 0 },
            open: Seq::empty(),
        }),
        // `*b`, the caret at 1.
        spec_shown(spec_people(), spec_reason(), seq![b'*', b'b'], 1) == (SpotModel {
            place: Place::Argument { start: 0 },
            open: Seq::empty(),
        }),
        // `*b`, the caret at 2.
        spec_shown(spec_people(), spec_reason(), seq![b'*', b'b'], 2) == (SpotModel {
            place: Place::Rest { start: 0 },
            open: Seq::empty(),
        }),
        // `@a *`, the caret at 4.
        spec_shown(spec_people(), spec_reason(), seq![b'@', b'a', b' ', b'*'], 4) == (SpotModel {
            place: Place::Rest { start: 3 },
            open: Seq::empty(),
        }),
{
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'*'].take(1),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Argument { start: 0 }, open: Seq::empty() })) by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'*', b'b'].take(1),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Argument { start: 0 }, open: Seq::empty() })) by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'*', b'b'].take(2),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Rest { start: 0 }, open: Seq::empty() })) by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'*'].take(4),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Rest { start: 3 }, open: Seq::empty() })) by (compute_only);
}

/// CL-13, in values: between two words, with the flags not given yet, and
/// whether an argument may follow.
pub proof fn lemma_cl13_between_in_values()
    ensures
// `@a `, the caret at 3.

        spec_shown(spec_people(), spec_reason(), seq![b'@', b'a', b' '], 3) == (SpotModel {
            place: Place::Between { argument: true },
            open: seq![0usize, 1usize, 2usize, 3usize],
        }),
        // `-nra `, the caret at 5.
        spec_shown(spec_people(), spec_reason(), seq![b'-', b'n', b'r', b'a', b' '], 5) == (
        SpotModel { place: Place::Between { argument: true }, open: seq![0usize, 3usize] }),
        // `-ia `, the caret at 4.
        spec_shown(spec_people(), spec_reason(), seq![b'-', b'i', b'a', b' '], 4) == (SpotModel {
            place: Place::Between { argument: true },
            open: seq![0usize, 1usize, 2usize, 3usize],
        }),
        // `@a `, the caret at 3.
        spec_shown(
            Arguments::People { least: 0, most: Some(1) },
            Follows::Nothing,
            seq![b'@', b'a', b' '],
            3,
        ) == (SpotModel {
            place: Place::Between { argument: false },
            open: seq![0usize, 1usize, 2usize, 3usize],
        }),
{
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' '].take(3),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel {
        place: Place::Between { argument: true },
        open: seq![0usize, 1usize, 2usize, 3usize],
    })) by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'n', b'r', b'a', b' '].take(5),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Between { argument: true }, open: seq![0usize, 3usize] }))
        by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'i', b'a', b' '].take(4),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel {
        place: Place::Between { argument: true },
        open: seq![0usize, 1usize, 2usize, 3usize],
    })) by (compute_only);
    assert(spec_spot_on(
        spec_sample(Arguments::People { least: 0, most: Some(1) }, Follows::Nothing),
        seq![b'@', b'a', b' '].take(3),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel {
        place: Place::Between { argument: false },
        open: seq![0usize, 1usize, 2usize, 3usize],
    })) by (compute_only);
}

/// CL-13, in values: the message or the reason, whatever is typed in it.
pub proof fn lemma_cl13_reasons_in_values()
    ensures
// `@a b -`, the caret at 6.

        spec_shown(spec_people(), spec_reason(), seq![b'@', b'a', b' ', b'b', b' ', b'-'], 6) == (
        SpotModel { place: Place::Rest { start: 3 }, open: Seq::empty() }),
        // `@a b --x`, the caret at 8.
        spec_shown(
            spec_people(),
            spec_reason(),
            seq![b'@', b'a', b' ', b'b', b' ', b'-', b'-', b'x'],
            8,
        ) == (SpotModel { place: Place::Rest { start: 3 }, open: Seq::empty() }),
        // `-ra b`, the caret at 5.
        spec_shown(spec_people(), spec_reason(), seq![b'-', b'r', b'a', b' ', b'b'], 5) == (
        SpotModel { place: Place::Rest { start: 4 }, open: Seq::empty() }),
        // `-`, the caret at 1.
        spec_place_at(
            TableModel { flags: Seq::empty(), arguments: Arguments::None, follows: spec_message() },
            seq![b'-'],
            0,
            Seq::empty(),
            1,
        ) == (SpotModel { place: Place::Rest { start: 0 }, open: Seq::empty() }),
{
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'b', b' ', b'-'].take(6),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Rest { start: 3 }, open: Seq::empty() })) by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'@', b'a', b' ', b'b', b' ', b'-', b'-', b'x'].take(8),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Rest { start: 3 }, open: Seq::empty() })) by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'r', b'a', b' ', b'b'].take(5),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Rest { start: 4 }, open: Seq::empty() })) by (compute_only);
    assert(spec_spot_on(
        TableModel { flags: Seq::empty(), arguments: Arguments::None, follows: spec_message() },
        seq![b'-'].take(1),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Rest { start: 0 }, open: Seq::empty() })) by (compute_only);
}

/// CL-13, in values: behind `--` neither an argument nor a flag completes.
pub proof fn lemma_cl13_behind_two_dashes_in_values()
    ensures
// `-- `, the caret at 3.

        spec_shown(spec_people(), spec_reason(), seq![b'-', b'-', b' '], 3) == (SpotModel {
            place: Place::Between { argument: false },
            open: Seq::empty(),
        }),
        // `-- -`, the caret at 4.
        spec_shown(spec_people(), spec_reason(), seq![b'-', b'-', b' ', b'-'], 4) == (SpotModel {
            place: Place::Rest { start: 3 },
            open: Seq::empty(),
        }),
        // `-- @`, the caret at 4.
        spec_shown(spec_people(), spec_reason(), seq![b'-', b'-', b' ', b'@'], 4) == (SpotModel {
            place: Place::Rest { start: 3 },
            open: Seq::empty(),
        }),
{
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'-', b' '].take(3),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Between { argument: false }, open: Seq::empty() }))
        by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'-', b' ', b'-'].take(4),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Rest { start: 3 }, open: Seq::empty() })) by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'-', b' ', b'@'].take(4),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Rest { start: 3 }, open: Seq::empty() })) by (compute_only);
}

/// CL-13, in values: where a mistake stands, nothing completes; where something
/// is still missing, all does.
pub proof fn lemma_cl13_mistakes_in_values()
    ensures
// `--reason -`, the caret at 10.

        spec_shown(
            spec_people(),
            spec_reason(),
            seq![b'-', b'-', b'r', b'e', b'a', b's', b'o', b'n', b' ', b'-'],
            10,
        ) == (SpotModel { place: Place::Nothing, open: Seq::empty() }),
        // `a`, the caret at 1.
        spec_shown(spec_people(), Follows::Nothing, seq![b'a'], 1) == (SpotModel {
            place: Place::Nothing,
            open: Seq::empty(),
        }),
        // `--x @a`, the caret at 6.
        spec_shown(spec_people(), Follows::Nothing, seq![b'-', b'-', b'x', b' ', b'@', b'a'], 6)
            == (SpotModel { place: Place::Nothing, open: Seq::empty() }),
        // `@a `, the caret at 3.
        spec_shown(
            Arguments::People { least: 2, most: None },
            Follows::Message { needed: true },
            seq![b'@', b'a', b' '],
            3,
        ) == (SpotModel {
            place: Place::Between { argument: true },
            open: seq![0usize, 1usize, 2usize, 3usize],
        }),
{
    assert(spec_spot_on(
        spec_sample(spec_people(), spec_reason()),
        seq![b'-', b'-', b'r', b'e', b'a', b's', b'o', b'n', b' ', b'-'].take(10),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Nothing, open: Seq::empty() })) by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), Follows::Nothing),
        seq![b'a'].take(1),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Nothing, open: Seq::empty() })) by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), Follows::Nothing),
        seq![b'-', b'-', b'x', b' ', b'@', b'a'].take(6),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Nothing, open: Seq::empty() })) by (compute_only);
    assert(spec_spot_on(
        spec_sample(Arguments::People { least: 2, most: None }, Follows::Message { needed: true }),
        seq![b'@', b'a', b' '].take(3),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel {
        place: Place::Between { argument: true },
        open: seq![0usize, 1usize, 2usize, 3usize],
    })) by (compute_only);
}

/// CL-13, in values: a caret in the middle of a word, at the end of the
/// command's name, before it, and behind the space that follows it.
pub proof fn lemma_cl13_carets_in_values()
    ensures
// `@ab`, the caret at 2.

        spec_shown(spec_people(), Follows::Nothing, seq![b'@', b'a', b'b'], 2) == (SpotModel {
            place: Place::Argument { start: 0 },
            open: Seq::empty(),
        }),
        // `/k`, the caret at 2, the text from 2.
        spec_place_at(
            spec_sample(spec_people(), Follows::Nothing),
            seq![b'/', b'k'],
            2,
            Seq::empty(),
            2,
        ) == (SpotModel { place: Place::Nothing, open: Seq::empty() }),
        // `/k @`, the caret at 1, the text from 3.
        spec_place_at(
            spec_sample(spec_people(), Follows::Nothing),
            seq![b'/', b'k', b' ', b'@'],
            3,
            Seq::empty(),
            1,
        ) == (SpotModel { place: Place::Nothing, open: Seq::empty() }),
        // `/k @`, the caret at 3, the text from 3.
        spec_place_at(
            spec_sample(spec_people(), Follows::Nothing),
            seq![b'/', b'k', b' ', b'@'],
            3,
            Seq::empty(),
            3,
        ) == (SpotModel {
            place: Place::Between { argument: true },
            open: seq![0usize, 1usize, 2usize, 3usize],
        }),
{
    assert(spec_spot_on(
        spec_sample(spec_people(), Follows::Nothing),
        seq![b'@', b'a', b'b'].take(2),
        Seq::empty(),
        spec_reader(0),
    ) == (SpotModel { place: Place::Argument { start: 0 }, open: Seq::empty() })) by (compute_only);
    assert(spec_spot_on(
        spec_sample(spec_people(), Follows::Nothing),
        seq![b'/', b'k', b' ', b'@'].take(3),
        Seq::empty(),
        spec_reader(3),
    ) == (SpotModel {
        place: Place::Between { argument: true },
        open: seq![0usize, 1usize, 2usize, 3usize],
    })) by (compute_only);
}

/// CL-13, in values: a caret in a mention and at its end, and past the draft's
/// end.
pub proof fn lemma_cl13_mentions_in_values()
    ensures
// `@a b`, the caret at 3, with a mention at `@a b`.

        spec_place_at(
            spec_sample(spec_people(), Follows::Nothing),
            seq![b'@', b'a', b' ', b'b'],
            0,
            seq![Mention { start: 0, end: 4 }],
            3,
        ) == (SpotModel { place: Place::Nothing, open: Seq::empty() }),
        // `@a b`, the caret at 4, with a mention at `@a b`.
        spec_place_at(
            spec_sample(spec_people(), Follows::Nothing),
            seq![b'@', b'a', b' ', b'b'],
            0,
            seq![Mention { start: 0, end: 4 }],
            4,
        ) == (SpotModel { place: Place::Argument { start: 0 }, open: Seq::empty() }),
        // `@a`, the caret at 3.
        spec_shown(spec_people(), Follows::Nothing, seq![b'@', b'a'], 3) == (SpotModel {
            place: Place::Nothing,
            open: Seq::empty(),
        }),
{
    assert(spec_spot_on(
        spec_sample(spec_people(), Follows::Nothing),
        seq![b'@', b'a', b' ', b'b'].take(4),
        seq![Mention { start: 0, end: 4 }],
        spec_reader(0),
    ) == (SpotModel { place: Place::Argument { start: 0 }, open: Seq::empty() })) by (compute_only);
}

} // verus!
