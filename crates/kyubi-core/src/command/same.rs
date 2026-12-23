// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a reading does not depend on: what a command needs (CL-21), and the
//! mentions behind the text (CL-14).
use vstd::prelude::*;

#[cfg(verus_only)]
use super::reader::lemma_flag_in;
#[cfg(verus_only)]
use super::words::*;
#[cfg(verus_only)]
use super::*;

verus! {

/// CL-21. Whether two tables are the same but for what they need.
pub(super) open spec fn spec_kin(one: TableModel, other: TableModel) -> bool {
    &&& one.flags == other.flags
    &&& spec_needing_nothing(one) == spec_needing_nothing(other)
}

proof fn lemma_kin_short(
    one: TableModel,
    other: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        spec_kin(one, other),
    ensures
        spec_short_flags(one, text, mentions, reader, at) == spec_short_flags(
            other,
            text,
            mentions,
            reader,
            at,
        ),
    decreases text.len() - at,
{
    if at < text.len() && !spec_break(text, mentions, at) {
        if let Some(flag) = spec_find_short(one.flags, text[at], 0) {
            lemma_kin_short(
                one,
                other,
                text,
                mentions,
                spec_with_bare(reader, flag, at + 1),
                at + 1,
            );
        }
    }
}

proof fn lemma_kin_word(
    one: TableModel,
    other: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        spec_kin(one, other),
    ensures
        spec_word(one, text, mentions, reader, at) == spec_word(other, text, mentions, reader, at),
        spec_wrong_rest(one, text, mentions, reader, at) == spec_wrong_rest(
            other,
            text,
            mentions,
            reader,
            at,
        ),
        forall|count: int|
            spec_takes_more(one.arguments, count) == spec_takes_more(other.arguments, count),
        spec_bare_message(one) == spec_bare_message(other),
{
    lemma_kin_short(one, other, text, mentions, reader, at + 1);
}

/// CL-21. What a command needs changes nothing of the words.
pub(super) proof fn lemma_kin_read(
    one: TableModel,
    other: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
)
    requires
        spec_kin(one, other),
    ensures
        spec_read_on(one, text, mentions, reader) == spec_read_on(other, text, mentions, reader),
    decreases text.len() - reader.at,
{
    let at = spec_word_start(text, mentions, reader.at);
    lemma_kin_word(one, other, text, mentions, reader, at);
    if let WordStep::Next(next) = spec_word(one, text, mentions, reader, at) {
        if at < text.len() && reader.at < next.at <= text.len() {
            lemma_kin_read(one, other, text, mentions, next);
        }
    }
}

/// CL-21. What a command needs changes nothing of what completes.
pub(super) proof fn lemma_kin_spot(
    one: TableModel,
    other: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
)
    requires
        spec_kin(one, other),
    ensures
        spec_spot_on(one, text, mentions, reader) == spec_spot_on(other, text, mentions, reader),
    decreases text.len() - reader.at,
{
    let at = spec_word_start(text, mentions, reader.at);
    lemma_kin_word(one, other, text, mentions, reader, at);
    if let WordStep::Next(next) = spec_word(one, text, mentions, reader, at) {
        if at < text.len() && next.at < text.len() && reader.at < next.at {
            lemma_kin_spot(one, other, text, mentions, next);
        }
    }
}

/// CL-21, whole.
pub(super) proof fn lemma_needs_count_last(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
)
    ensures
        ({
            let least = spec_needing_nothing(table);
            &&& spec_kin(table, least)
            &&& spec_read_on(table, text, mentions, spec_reader(from)) == spec_read_on(
                least,
                text,
                mentions,
                spec_reader(from),
            )
            &&& spec_spot_on(table, text, mentions, spec_reader(from)) == spec_spot_on(
                least,
                text,
                mentions,
                spec_reader(from),
            )
            &&& forall|reading: ReadingModel| #[trigger] spec_missing(least, reading) is None
        }),
{
    let least = spec_needing_nothing(table);
    lemma_kin_read(table, least, text, mentions, spec_reader(from));
    lemma_kin_spot(table, least, text, mentions, spec_reader(from));
}

/// CL-14. Whether two mention lists are the same up to `len`.
pub(super) open spec fn spec_alike(len: int, one: Seq<Mention>, other: Seq<Mention>) -> bool {
    &&& forall|at: int|
        0 <= at < len ==> #[trigger] spec_covered(one, at) == spec_covered(other, at)
    &&& forall|start: int, end: int|
        0 <= start <= end <= len ==> #[trigger] spec_span(one, start, end) == spec_span(
            other,
            start,
            end,
        )
}

proof fn lemma_alike_word_start(text: Seq<u8>, one: Seq<Mention>, other: Seq<Mention>, at: int)
    requires
        spec_alike(text.len() as int, one, other),
    ensures
        spec_word_start(text, one, at) == spec_word_start(text, other, at),
    decreases text.len() - at,
{
    if at < text.len() {
        lemma_alike_word_start(text, one, other, at + 1);
    }
}

proof fn lemma_alike_word_end(text: Seq<u8>, one: Seq<Mention>, other: Seq<Mention>, at: int)
    requires
        spec_alike(text.len() as int, one, other),
    ensures
        spec_word_end(text, one, at) == spec_word_end(text, other, at),
    decreases text.len() - at,
{
    if at < text.len() {
        lemma_alike_word_end(text, one, other, at + 1);
    }
}

proof fn lemma_alike_name_end(text: Seq<u8>, one: Seq<Mention>, other: Seq<Mention>, at: int)
    requires
        spec_alike(text.len() as int, one, other),
        0 <= at,
    ensures
        spec_name_end(text, one, at) == spec_name_end(text, other, at),
    decreases text.len() - at,
{
    if at < text.len() {
        lemma_alike_name_end(text, one, other, at + 1);
    }
}

proof fn lemma_alike_hidden_flag(
    text: Seq<u8>,
    one: Seq<Mention>,
    other: Seq<Mention>,
    at: int,
    end: int,
)
    requires
        spec_alike(text.len() as int, one, other),
    ensures
        spec_hidden_flag(text, one, at, end) == spec_hidden_flag(text, other, at, end),
    decreases end - at,
{
    if at < end {
        lemma_alike_hidden_flag(text, one, other, at + 1, end);
    }
}

proof fn lemma_alike_close(text: Seq<u8>, one: Seq<Mention>, other: Seq<Mention>, mark: u8, at: int)
    requires
        spec_alike(text.len() as int, one, other),
    ensures
        spec_close(text, one, mark, at) == spec_close(text, other, mark, at),
    decreases text.len() - at,
{
    if 0 <= at < text.len() {
        lemma_alike_close(text, one, other, mark, at + 1);
        if at + 2 <= text.len() {
            lemma_alike_close(text, one, other, mark, at + 2);
        }
    }
}

proof fn lemma_alike_value(text: Seq<u8>, one: Seq<Mention>, other: Seq<Mention>, at: int)
    requires
        spec_alike(text.len() as int, one, other),
    ensures
        spec_plain_value(text, one, at) == spec_plain_value(text, other, at),
        spec_value(text, one, at) == spec_value(text, other, at),
{
    lemma_alike_word_end(text, one, other, at);
    lemma_alike_hidden_flag(text, one, other, at, spec_word_end(text, one, at));
    if spec_quoted(text, one, at) {
        lemma_alike_close(text, one, other, text[at], at + 1);
    }
}

proof fn lemma_alike_with_value(
    text: Seq<u8>,
    one: Seq<Mention>,
    other: Seq<Mention>,
    reader: Reader,
    flag: int,
    at: int,
)
    requires
        spec_alike(text.len() as int, one, other),
        0 <= at <= text.len(),
    ensures
        spec_with_value(text, one, reader, flag, at) == spec_with_value(
            text,
            other,
            reader,
            flag,
            at,
        ),
{
    lemma_alike_value(text, one, other, at);
    lemma_value(text, one, at);
    match spec_value(text, one, at) {
        ValueEnd::Behind(behind) => {
            lemma_alike_word_end(text, one, other, behind);
            lemma_word_end(text, one, behind);
        },
        ValueEnd::Flag(hidden) => {
            lemma_alike_word_end(text, one, other, hidden);
            lemma_word_end(text, one, hidden);
        },
        _ => {},
    }
}

proof fn lemma_alike_next_word(
    text: Seq<u8>,
    one: Seq<Mention>,
    other: Seq<Mention>,
    reader: Reader,
    flag: int,
    written: Span,
    at: int,
)
    requires
        spec_alike(text.len() as int, one, other),
        0 <= at <= text.len(),
    ensures
        spec_with_next_word(text, one, reader, flag, written, at) == spec_with_next_word(
            text,
            other,
            reader,
            flag,
            written,
            at,
        ),
{
    let word = spec_word_start(text, one, at);
    lemma_alike_word_start(text, one, other, at);
    lemma_word_start(text, one, at);
    lemma_alike_word_end(text, one, other, word);
    lemma_word_end(text, one, word);
    lemma_alike_with_value(text, one, other, reader, flag, word);
}

proof fn lemma_alike_short(
    table: TableModel,
    text: Seq<u8>,
    one: Seq<Mention>,
    other: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        spec_alike(text.len() as int, one, other),
        0 <= at <= text.len(),
    ensures
        spec_short_flags(table, text, one, reader, at) == spec_short_flags(
            table,
            text,
            other,
            reader,
            at,
        ),
    decreases text.len() - at,
{
    if at < text.len() && !spec_break(text, one, at) {
        lemma_alike_word_end(text, one, other, at);
        lemma_word_end(text, one, at);
        lemma_char_end(text, at + 1);
        if let Some(flag) = spec_find_short(table.flags, text[at], 0) {
            let next = spec_with_bare(reader, flag, at + 1);
            lemma_alike_short(table, text, one, other, next, at + 1);
            lemma_alike_with_value(text, one, other, reader, flag, at + 1);
            lemma_alike_next_word(
                text,
                one,
                other,
                reader,
                flag,
                spec_span(one, at, at + 1),
                at + 1,
            );
        }
    }
}

proof fn lemma_alike_long(
    table: TableModel,
    text: Seq<u8>,
    one: Seq<Mention>,
    other: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        spec_alike(text.len() as int, one, other),
        0 <= at,
        at + 2 <= text.len(),
    ensures
        spec_long_flag(table, text, one, reader, at) == spec_long_flag(
            table,
            text,
            other,
            reader,
            at,
        ),
{
    let end = spec_name_end(text, one, at + 2);
    lemma_alike_name_end(text, one, other, at + 2);
    lemma_name_end(text, one, at + 2);
    if let Found::Flag(flag) = spec_find_long(table.flags, text.subrange(at + 2, end)) {
        if end < text.len() {
            lemma_alike_with_value(text, one, other, reader, flag, end + 1);
        }
        lemma_alike_next_word(text, one, other, reader, flag, spec_span(one, at, end), end);
    }
}

proof fn lemma_alike_word(
    table: TableModel,
    text: Seq<u8>,
    one: Seq<Mention>,
    other: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        spec_alike(text.len() as int, one, other),
        0 <= at < text.len(),
    ensures
        spec_word(table, text, one, reader, at) == spec_word(table, text, other, reader, at),
{
    lemma_alike_word_end(text, one, other, at);
    lemma_word_end(text, one, at);
    if spec_flag_word(text, one, at) {
        if at + 2 <= text.len() {
            lemma_alike_long(table, text, one, other, reader, at);
        }
        lemma_alike_short(table, text, one, other, reader, at + 1);
    }
}

proof fn lemma_alike_flag_in(text: Seq<u8>, one: Seq<Mention>, other: Seq<Mention>, at: int)
    requires
        spec_alike(text.len() as int, one, other),
        0 <= at <= text.len(),
    ensures
        spec_flag_in(text, one, at) == spec_flag_in(text, other, at),
    decreases text.len() - at,
{
    let word = spec_word_start(text, one, at);
    lemma_alike_word_start(text, one, other, at);
    lemma_alike_value(text, one, other, word);
    let reach = match spec_value(text, one, word) {
        ValueEnd::At(end) => ValueEnd::At(end),
        _ => spec_plain_value(text, one, word),
    };
    if let ValueEnd::At(end) = reach {
        if at < end <= text.len() {
            lemma_alike_flag_in(text, one, other, end);
        }
    }
}

/// CL-14. A text reads the same over two mention lists that are the same up to
/// its end.
pub(super) proof fn lemma_alike_read(
    table: TableModel,
    text: Seq<u8>,
    one: Seq<Mention>,
    other: Seq<Mention>,
    reader: Reader,
)
    requires
        spec_alike(text.len() as int, one, other),
        0 <= reader.at <= text.len(),
    ensures
        spec_read_on(table, text, one, reader) == spec_read_on(table, text, other, reader),
    decreases text.len() - reader.at,
{
    let at = spec_word_start(text, one, reader.at);
    lemma_alike_word_start(text, one, other, reader.at);
    lemma_word_start(text, one, reader.at);
    if at < text.len() {
        lemma_alike_word(table, text, one, other, reader, at);
        match spec_word(table, text, one, reader, at) {
            WordStep::Next(next) => {
                if reader.at < next.at <= text.len() {
                    lemma_alike_read(table, text, one, other, next);
                }
            },
            WordStep::Rest => {
                lemma_alike_flag_in(text, one, other, at);
                lemma_flag_in(text, one, at);
                if let Some(flag) = spec_flag_in(text, one, at) {
                    lemma_alike_word_end(text, one, other, flag);
                    lemma_word_end(text, one, flag);
                }
            },
            WordStep::Wrong(_) => {},
        }
    }
}

/// CL-14. The mentions behind the caret count for nothing before it.
pub(super) proof fn lemma_first_mentions(mentions: Seq<Mention>, caret: int, count: int)
    requires
        0 <= count <= mentions.len(),
        forall|i: int|
            count <= i < mentions.len() ==> caret <= (#[trigger] mentions[i]).start
                < mentions[i].end,
    ensures
        spec_alike(caret, mentions, mentions.take(count)),
    decreases mentions.len() - count,
{
    let less = mentions.take(count);
    assert forall|at: int| 0 <= at < caret implies #[trigger] spec_covered(mentions, at)
        == spec_covered(less, at) by {
        lemma_covered(mentions, at);
        lemma_covered(less, at);
        if spec_covered(mentions, at) {
            let i = choose|i: int|
                0 <= i < mentions.len() && (#[trigger] mentions[i]).start <= at < mentions[i].end;
            assert(less[i] == mentions[i]);
        }
        if spec_covered(less, at) {
            let i = choose|i: int|
                0 <= i < less.len() && (#[trigger] less[i]).start <= at < less[i].end;
        }
    }
    assert forall|start: int, end: int| 0 <= start <= end <= caret implies #[trigger] spec_span(
        mentions,
        start,
        end,
    ) == spec_span(less, start, end) by {
        lemma_first_holds(mentions, caret, count, start, end, mentions.len() as int);
        lemma_first_holds(mentions, caret, count, start, end, count);
    }
}

proof fn lemma_first_holds(
    mentions: Seq<Mention>,
    caret: int,
    count: int,
    start: int,
    end: int,
    upto: int,
)
    requires
        0 <= count <= mentions.len(),
        forall|i: int|
            count <= i < mentions.len() ==> caret <= (#[trigger] mentions[i]).start
                < mentions[i].end,
        0 <= start <= end <= caret,
        0 <= upto <= mentions.len(),
    ensures
        upto >= count ==> spec_holds(mentions, start, end, upto) == spec_holds(
            mentions,
            start,
            end,
            count,
        ),
        upto <= count ==> spec_holds(mentions, start, end, upto) == spec_holds(
            mentions.take(count),
            start,
            end,
            upto,
        ),
    decreases upto,
{
    if upto > 0 {
        lemma_first_holds(mentions, caret, count, start, end, upto - 1);
    }
}

} // verus!
