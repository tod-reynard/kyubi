// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What looks like a flag is never lost (CL-8): no value and no reason holds
//! it.
use vstd::prelude::*;

#[cfg(verus_only)]
use super::reader::*;
#[cfg(verus_only)]
use super::words::*;
#[cfg(verus_only)]
use super::*;

verus! {

/// CL-8. Whether something at `at` looks like a flag and starts a word or
/// stands behind white space that parts no words.
pub(super) open spec fn spec_shown_flag(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    at: int,
) -> bool {
    &&& 1 <= at < text.len()
    &&& spec_looks(text, mentions, at)
    &&& spec_break(text, mentions, at - 1) || spec_behind_wide(text, at) && spec_plain_names(table)
}

/// Whether no quotation mark stands from `from` on.
pub(super) open spec fn spec_unmarked(text: Seq<u8>, from: int) -> bool {
    forall|i: int| from <= i < text.len() ==> (#[trigger] text[i]) != b'"' && text[i] != b'\''
}

/// A value that starts before such a place ends before it.
proof fn lemma_value_before(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    start: int,
    at: int,
)
    requires
        spec_shown_flag(table, text, mentions, at),
        0 <= start < at,
        spec_unmarked(text, start),
    ensures
        spec_value(text, mentions, start) == spec_plain_value(text, mentions, start),
        spec_value(text, mentions, start) matches ValueEnd::At(end) ==> end < at,
        spec_word_end(text, mentions, start) != at,
{
    let end = spec_word_end(text, mentions, start);
    lemma_plain_value(text, mentions, start);
    lemma_word_end(text, mentions, start);
}

proof fn lemma_next_word_before(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    flag: int,
    written: Span,
    from: int,
    at: int,
)
    requires
        spec_shown_flag(table, text, mentions, at),
        0 <= from <= at,
        spec_unmarked(text, from),
    ensures
        spec_with_next_word(text, mentions, reader, flag, written, from) matches WordStep::Next(
            next,
        ) ==> next.at < at,
{
    let word = spec_word_start(text, mentions, from);
    lemma_word_start(text, mentions, from);
    if at < word {
        assert(spec_break(text, mentions, at));
    }
    if word < at {
        lemma_value_before(table, text, mentions, word, at);
    }
}

proof fn lemma_short_before(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    from: int,
    at: int,
)
    requires
        spec_shown_flag(table, text, mentions, at),
        0 <= from <= at,
        spec_unmarked(text, from),
    ensures
        spec_short_flags(table, text, mentions, reader, from) matches WordStep::Next(next)
            ==> next.at < at,
    decreases at - from,
{
    if from < at && !spec_break(text, mentions, from) && !spec_covered(mentions, from) {
        if let Some(flag) = spec_find_short(table.flags, text[from], 0) {
            if table.flags[flag].takes is Nothing {
                lemma_short_before(
                    table,
                    text,
                    mentions,
                    spec_with_bare(reader, flag, from + 1),
                    from + 1,
                    at,
                );
            } else {
                lemma_value_before(table, text, mentions, from + 1, at);
                lemma_next_word_before(
                    table,
                    text,
                    mentions,
                    reader,
                    flag,
                    spec_span(mentions, from, from + 1),
                    from + 1,
                    at,
                );
            }
        }
    }
}

proof fn lemma_long_before(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    from: int,
    at: int,
)
    requires
        spec_shown_flag(table, text, mentions, at),
        0 <= from < at,
        text[from] == b'-',
        text[from + 1] == b'-',
        spec_unmarked(text, from),
    ensures
        spec_long_flag(table, text, mentions, reader, from) matches WordStep::Next(next) ==> next.at
            < at,
{
    let end = spec_name_end(text, mentions, from + 2);
    let name = text.subrange(from + 2, end);
    lemma_name_end(text, mentions, from + 2);
    lemma_find_long(table.flags, name);
    if let Found::Flag(flag) = spec_find_long(table.flags, name) {
        if at < end {
            let long = table.flags[flag].long;
            let k = at - from - 2;
            assert(name[k - 1] == long[k - 1]);
            if k >= 2 {
                assert(name[k - 2] == long[k - 2]);
            }
            if k >= 3 {
                assert(name[k - 3] == long[k - 3]);
            }
            assert(spec_behind_wide(table.flags[flag].long, k));
        } else {
            lemma_next_word_before(
                table,
                text,
                mentions,
                reader,
                flag,
                spec_span(mentions, from, end),
                end,
                at,
            );
        }
    }
}

/// The reader goes on before such a place, unless it stands inside an
/// argument.
proof fn lemma_step_before(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    from: int,
    at: int,
)
    requires
        spec_shown_flag(table, text, mentions, at),
        0 <= from < at,
        !spec_break(text, mentions, from),
        !spec_ends_flags(text, mentions, from),
        spec_unmarked(text, from),
    ensures
        spec_word(table, text, mentions, reader, from) matches WordStep::Next(next) ==> next.at < at
            || spec_break(text, mentions, at - 1) == false && !spec_flag_word(text, mentions, from)
            && at < next.at,
{
    lemma_word_end(text, mentions, from);
    if spec_word(table, text, mentions, reader, from) is Next {
        if spec_flag_word(text, mentions, from) {
            if text[from + 1] == b'-' && !spec_covered(mentions, from + 1) {
                lemma_long_before(table, text, mentions, reader, from, at);
            } else {
                lemma_short_before(table, text, mentions, reader, from + 1, at);
            }
        } else {
            let end = spec_word_end(text, mentions, from);
        }
    }
}

/// CL-8. A reason that holds such a place is refused.
proof fn lemma_flag_in_finds(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    from: int,
    at: int,
)
    requires
        0 <= from <= at < text.len(),
        spec_looks(text, mentions, at),
        at == spec_word_start(text, mentions, from) || spec_shown_flag(table, text, mentions, at),
        spec_unmarked(text, from),
    ensures
        spec_flag_in(text, mentions, from) is Some,
    decreases text.len() - from,
{
    let word = spec_word_start(text, mentions, from);
    lemma_word_start(text, mentions, from);
    if word != at {
        if at < word {
            assert(spec_break(text, mentions, at));
        }
        lemma_value_before(table, text, mentions, word, at);
        lemma_plain_value(text, mentions, word);
        if !spec_looks(text, mentions, word) {
            if let ValueEnd::At(end) = spec_plain_value(text, mentions, word) {
                lemma_flag_in_finds(table, text, mentions, end, at);
            }
        }
    }
}

/// Whether no `--` alone starts a word from `from` up to `at`.
pub(super) open spec fn spec_no_dashes(text: Seq<u8>, from: int, at: int) -> bool {
    forall|i: int|
        from <= i <= at && (i == from || spec_space(text[i - 1])) && (#[trigger] text[i]) == b'-'
            && text[i + 1] == b'-' ==> i + 2 < text.len() && !spec_space(text[i + 2])
}

/// CL-8. Whether a flag given is the one that the word at `at` names.
pub(super) open spec fn spec_gives(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    at: int,
    given: Given,
) -> bool {
    if text[at + 1] == b'-' {
        spec_find_long(table.flags, text.subrange(at + 2, spec_name_end(text, mentions, at + 2)))
            == Found::Flag(given.flag as int)
    } else {
        spec_find_short(table.flags, text[at + 1], 0) == Some(given.flag as int)
    }
}

/// CL-8. The word of a flag gives it first.
proof fn lemma_gives(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        table.flags.len() <= usize::MAX,
        0 <= at,
        at + 1 < text.len(),
        spec_flag_word(text, mentions, at),
        !spec_ends_flags(text, mentions, at),
        text[at + 1] == b'-' || spec_letter(text[at + 1]),
        !reader.ended,
        !spec_bare_message(table),
    ensures
        spec_word(table, text, mentions, reader, at) matches WordStep::Next(next)
            ==> next.flags.len() > reader.flags.len() && spec_gives(
            table,
            text,
            mentions,
            at,
            next.flags[reader.flags.len() as int],
        ),
{
    if text[at + 1] == b'-' && !spec_covered(mentions, at + 1) {
        let end = spec_name_end(text, mentions, at + 2);
        lemma_find_long(table.flags, text.subrange(at + 2, end));
    } else {
        lemma_find_short(table.flags, text[at + 1], 0);
        if let Some(flag) = spec_find_short(table.flags, text[at + 1], 0) {
            let next = spec_with_bare(reader, flag, at + 2);
            lemma_shape_short(table, text, mentions, next, at + 2);
        }
    }
}

/// CL-8. No flag is lost, from any reader before it on.
pub(super) proof fn lemma_flag_not_lost(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        table.flags.len() <= usize::MAX,
        !(table.follows is Message),
        spec_reader_ok(text, from, mentions, reader),
        !reader.ended,
        reader.at <= at,
        at + 1 < text.len(),
        text[at] == b'-' && !spec_covered(mentions, at),
        text[at + 1] == b'-' || spec_letter(text[at + 1]),
        at == from || spec_break(text, mentions, at - 1),
        spec_unmarked(text, from),
        spec_no_dashes(text, from, at),
    ensures
        spec_read_on(table, text, mentions, reader) matches Ok(reading) ==> exists|i: int|
            0 <= i < reading.flags.len() && spec_gives(
                table,
                text,
                mentions,
                at,
                #[trigger] reading.flags[i],
            ),
    decreases text.len() - reader.at,
{
    let word = spec_word_start(text, mentions, reader.at);
    lemma_next_start(text, from, mentions, reader);
    lemma_word_start(text, mentions, reader.at);
    if at < word {
        assert(spec_break(text, mentions, at));
    }
    lemma_two_dashes(text, mentions, word);
    lemma_word_rest(table, text, mentions, reader, word);
    match spec_word(table, text, mentions, reader, word) {
        WordStep::Next(next) => {
            lemma_word_next(table, text, mentions, reader, word);
            if word == at {
                lemma_gives(table, text, mentions, reader, at);
                lemma_read_keeps(table, text, mentions, next);
                if let Ok(reading) = spec_read_on(table, text, mentions, next) {
                    let i = reader.flags.len() as int;
                    assert(reading.flags[i] == next.flags[i]);
                }
            } else {
                lemma_step_before(table, text, mentions, reader, word, at);
                lemma_flag_not_lost(table, text, from, mentions, next, at);
            }
        },
        WordStep::Rest => {
            lemma_flag_in_finds(table, text, mentions, word, at);
        },
        WordStep::Wrong(_) => {},
    }
}

/// CL-8. No longer dash and no other white space is a way around, for a table
/// whose long names hold no such white space.
pub(super) proof fn lemma_nothing_hides(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        text.len() <= usize::MAX,
        mentions.len() <= usize::MAX,
        spec_apart(mentions),
        spec_plain_names(table),
        !(table.follows is Message),
        spec_reader_ok(text, from, mentions, reader),
        !reader.ended,
        reader.at <= at < text.len(),
        spec_looks(text, mentions, at),
        at > from && spec_behind_wide(text, at) || spec_long_dash(text, at) && (at == from
            || spec_break(text, mentions, at - 1)),
        spec_unmarked(text, from),
        spec_no_dashes(text, from, at),
    ensures
        spec_read_on(table, text, mentions, reader) matches Ok(reading) ==> exists|i: int|
            0 <= i < reading.args.len() && (#[trigger] reading.args[i]).start < at
                < reading.args[i].end && !(reading.args[i].holds is Mention),
    decreases text.len() - reader.at,
{
    let word = spec_word_start(text, mentions, reader.at);
    lemma_next_start(text, from, mentions, reader);
    lemma_word_start(text, mentions, reader.at);
    if at < word {
        assert(spec_break(text, mentions, at));
    }
    lemma_two_dashes(text, mentions, word);
    lemma_word_rest(table, text, mentions, reader, word);
    match spec_word(table, text, mentions, reader, word) {
        WordStep::Next(next) => {
            lemma_word_next(table, text, mentions, reader, word);
            if word != at {
                lemma_step_before(table, text, mentions, reader, word, at);
                if next.at < at {
                    lemma_nothing_hides(table, text, from, mentions, next, at);
                } else {
                    let i = reader.args.len() as int;
                    let arg = spec_span(mentions, word, next.at);
                    lemma_read_keeps(table, text, mentions, next);
                    lemma_covered(mentions, at);
                    lemma_holds_plain(mentions, word, next.at, mentions.len() as int);
                    if let Ok(reading) = spec_read_on(table, text, mentions, next) {
                        assert(reading.args[i] == arg);
                    }
                }
            }
        },
        WordStep::Rest => {
            lemma_flag_in_finds(table, text, mentions, word, at);
        },
        WordStep::Wrong(_) => {},
    }
}

} // verus!
