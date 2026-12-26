// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What completes at the caret is what a command that is cut there says, and
//! what the whole of it takes (CL-14).
use vstd::prelude::*;

#[cfg(verus_only)]
use super::cut::*;
#[cfg(verus_only)]
use super::reader::*;
#[cfg(verus_only)]
use super::same::*;
#[cfg(verus_only)]
use super::words::*;
#[cfg(verus_only)]
use super::*;

verus! {

/// CL-14. What stands at the end of a text and what the text says, as
/// [`lemma_cl14_completion_says_what_the_cut_draft_says`](super::lemma_cl14_completion_says_what_the_cut_draft_says)
/// has them.
pub(super) open spec fn spec_says(
    text: Seq<u8>,
    from: int,
    place: Place,
    read: Result<ReadingModel, Mistake>,
) -> bool {
    let caret = text.len() as int;
    let last = (caret - 1) as usize;
    let dash = place == (Place::Flag { start: last }) && caret > 0 && text[caret - 1] == b'-';
    let spaced = caret > 0 && spec_space(text[caret - 1]);
    &&& place matches Place::Argument { start } ==> (read matches Ok(reading) && reading.args.len()
        > 0 && reading.args.last().start == start && reading.args.last().end == caret)
    &&& (read matches Ok(reading) && reading.args.len() > 0 && reading.args.last().end == caret)
        ==> place is Argument
    &&& place matches Place::Value { flag, start } ==> match read {
        Ok(reading) => reading.flags.len() > 0 && reading.flags.last().flag == flag && (
        reading.flags.last().value matches Some(value) && value.start == start && value.end
            == caret),
        Err(mistake) => mistake.kind == (MistakeKind::UnclosedQuote { flag }) && mistake.span.start
            == start || mistake.kind == (MistakeKind::MissingValue { flag }) && start == caret
            && spaced,
    }
    &&& match read {
        Ok(reading) => reading.flags.len() > 0 && (reading.flags.last().value matches Some(value)
            && value.end == caret),
        Err(mistake) => mistake.kind is UnclosedQuote || mistake.kind is MissingValue && spaced,
    } ==> place is Value
    &&& place matches Place::Rest { start } ==> match read {
        Ok(reading) => reading.rest == Some(start),
        Err(mistake) => mistake.kind is FlagInReason && start <= mistake.span.start
            || mistake.kind is ReasonTwice && start == mistake.span.start,
    }
    &&& (read matches Ok(reading) && reading.rest is Some) ==> place is Rest || dash && (
    read matches Ok(reading) && reading.rest == Some(last))
    &&& (read matches Err(mistake) && mistake.kind is FlagInReason) ==> place is Rest
    &&& (read matches Err(mistake) && mistake.kind is ReasonTwice) ==> place is Rest || dash
    &&& place is Between ==> (read matches Ok(reading) && reading.rest is None) && (caret == from
        || spaced)
    &&& place is Nothing ==> read is Err
}

/// Whether the word from `at` on is a flag's name that is still being typed.
spec fn spec_naming(text: Seq<u8>, mentions: Seq<Mention>, at: int) -> bool {
    &&& spec_name_end(text, mentions, at) >= text.len()
    &&& spec_span(mentions, at, text.len() as int).holds is Text
}

/// CL-13. A value still to come is named by the flag alone where no white
/// space stands behind it.
proof fn lemma_missing_short(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    word: int,
    at: int,
)
    requires
        text.len() <= usize::MAX,
        spec_apart(mentions),
        mentions.len() <= usize::MAX,
        0 <= word < at <= text.len(),
        forall|i: int| word <= i < at ==> !#[trigger] spec_covered(mentions, i),
        spec_name_end(text, mentions, word) == spec_name_end(text, mentions, at),
        spec_short_flags(table, text, mentions, reader, at) matches WordStep::Wrong(mistake)
            && mistake.kind is MissingValue,
    ensures
        spec_naming(text, mentions, word) <==> !spec_space(text[text.len() - 1]),
    decreases text.len() - at,
{
    let len = text.len() as int;
    let flag = spec_find_short(table.flags, text[at], 0)->0;
    assert(spec_name_end(text, mentions, at) == spec_name_end(text, mentions, at + 1));
    if table.flags[flag].takes is Nothing {
        lemma_missing_short(
            table,
            text,
            mentions,
            spec_with_bare(reader, flag, at + 1),
            word,
            at + 1,
        );
    } else {
        lemma_word_start(text, mentions, at + 1);
        if at + 1 == len {
            lemma_span_text(mentions, word, len);
        } else {
            assert(spec_break(text, mentions, len - 1));
        }
    }
}

proof fn lemma_missing_long(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        text.len() <= usize::MAX,
        spec_apart(mentions),
        mentions.len() <= usize::MAX,
        0 <= at,
        at + 2 <= text.len(),
        text[at] == b'-',
        text[at + 1] == b'-',
        spec_long_flag(table, text, mentions, reader, at) matches WordStep::Wrong(mistake)
            && mistake.kind is MissingValue,
    ensures
        spec_naming(text, mentions, at) <==> !spec_space(text[text.len() - 1]),
{
    let len = text.len() as int;
    let end = spec_name_end(text, mentions, at + 2);
    lemma_name_end(text, mentions, at + 2);
    assert(spec_name_end(text, mentions, at + 1) == end);
    lemma_word_start(text, mentions, end);
    if end == len {
        lemma_text_uncovered(mentions, at, end, len - 1);
    } else {
        assert(spec_break(text, mentions, len - 1));
    }
}

proof fn lemma_missing(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        text.len() <= usize::MAX,
        spec_apart(mentions),
        mentions.len() <= usize::MAX,
        0 <= at < text.len(),
        spec_word(table, text, mentions, reader, at) matches WordStep::Wrong(mistake)
            && mistake.kind is MissingValue,
    ensures
        spec_naming(text, mentions, at) <==> !spec_space(text[text.len() - 1]),
{
    if text[at + 1] == b'-' && !spec_covered(mentions, at + 1) {
        lemma_missing_long(table, text, mentions, reader, at);
    } else {
        lemma_missing_short(table, text, mentions, reader, at, at + 1);
    }
}

/// CL-14. The same where at most one word is left.
pub(super) proof fn lemma_last_says(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    reader: Reader,
)
    requires
        text.len() <= usize::MAX,
        spec_apart(mentions),
        mentions.len() <= usize::MAX,
        spec_reader_ok(text, from, mentions, reader),
        reader.at < text.len() || reader.at == from && reader.flags.len() == 0 && reader.args.len()
            == 0,
        spec_args_ok(table, text, from, mentions, reader.args, reader.at),
        spec_flags_ok(table, text, from, mentions, reader.flags, reader.at),
        ({
            let at = spec_word_start(text, mentions, reader.at);
            at < text.len() ==> (spec_word(
                table,
                text,
                mentions,
                reader,
                at,
            ) matches WordStep::Next(next) ==> next.at >= text.len())
        }),
    ensures
        spec_says(
            text,
            from,
            spec_spot_on(table, text, mentions, reader).place,
            spec_read_on(table, text, mentions, reader),
        ),
{
    let len = text.len() as int;
    let at = spec_word_start(text, mentions, reader.at);
    lemma_next_start(text, from, mentions, reader);
    if at >= len {
        lemma_word_start(text, mentions, reader.at);
        if reader.at < len {
            assert(spec_break(text, mentions, len - 1));
        }
    } else {
        lemma_sound_word(table, text, from, mentions, reader, at);
        lemma_flag_in(text, mentions, at);
        match spec_word(table, text, mentions, reader, at) {
            WordStep::Next(next) => {
                lemma_word_next(table, text, mentions, reader, at);
                let reading = ReadingModel { flags: next.flags, args: next.args, rest: None };
                assert(spec_read_on(table, text, mentions, next) == Ok::<ReadingModel, Mistake>(
                    reading,
                ));
            },
            WordStep::Rest => {},
            WordStep::Wrong(mistake) => {
                if mistake.kind is MissingValue {
                    lemma_missing(table, text, mentions, reader, at);
                }
            },
        }
    }
}

/// CL-14. What stands at the end of a text, and what the text says.
pub(super) proof fn lemma_spot_says(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    reader: Reader,
)
    requires
        text.len() <= usize::MAX,
        spec_apart(mentions),
        mentions.len() <= usize::MAX,
        spec_reader_ok(text, from, mentions, reader),
        reader.at < text.len() || reader.at == from && reader.flags.len() == 0 && reader.args.len()
            == 0,
        spec_args_ok(table, text, from, mentions, reader.args, reader.at),
        spec_flags_ok(table, text, from, mentions, reader.flags, reader.at),
    ensures
        spec_says(
            text,
            from,
            spec_spot_on(table, text, mentions, reader).place,
            spec_read_on(table, text, mentions, reader),
        ),
    decreases text.len() - reader.at,
{
    hide(spec_says);
    let at = spec_word_start(text, mentions, reader.at);
    lemma_next_start(text, from, mentions, reader);
    if at < text.len() {
        if let WordStep::Next(next) = spec_word(table, text, mentions, reader, at) {
            if next.at < text.len() {
                lemma_sound_word(table, text, from, mentions, reader, at);
                lemma_word_next(table, text, mentions, reader, at);
                lemma_spot_says(table, text, from, mentions, next);
                return;
            }
        }
    }
    lemma_last_says(table, text, from, mentions, reader);
}

/// CL-14. What completes at a caret in a command that is read without a
/// mistake.
pub(super) open spec fn spec_shows(
    text: Seq<u8>,
    reading: ReadingModel,
    caret: int,
    place: Place,
) -> bool {
    &&& forall|i: int|
        0 <= i < reading.args.len() && (#[trigger] reading.args[i]).start < caret
            <= reading.args[i].end ==> place == (Place::Argument { start: reading.args[i].start })
    &&& forall|i: int|
        0 <= i < reading.flags.len() ==> ((#[trigger] reading.flags[i]).value matches Some(value)
            ==> (value.start < caret <= value.end ==> place == (Place::Value {
            flag: reading.flags[i].flag,
            start: value.start,
        })))
    &&& reading.rest matches Some(rest) ==> (rest < caret ==> place == (Place::Rest { start: rest })
        || place == (Place::Flag { start: rest }) && caret == rest + 1 && text[rest as int] == b'-'
        || place == (Place::Argument { start: rest }) && caret == rest + 1 && text[rest as int]
        == b'*' && reading.args.len() == 0)
}

/// What is read from a word on starts there or behind it.
proof fn lemma_later(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    reader: Reader,
)
    requires
        text.len() <= usize::MAX,
        spec_apart(mentions),
        mentions.len() <= usize::MAX,
        spec_reader_ok(text, from, mentions, reader),
        spec_args_ok(table, text, from, mentions, reader.args, reader.at),
        spec_flags_ok(table, text, from, mentions, reader.flags, reader.at),
    ensures
        ({
            let at = spec_word_start(text, mentions, reader.at);
            spec_read_on(table, text, mentions, reader) matches Ok(reading) ==> {
                &&& spec_kept(reader.args, reading.args)
                &&& spec_kept(reader.flags, reading.flags)
                &&& forall|i: int|
                    reader.args.len() <= i < reading.args.len() ==> at <= (
                    #[trigger] reading.args[i]).start
                &&& forall|i: int|
                    reader.flags.len() <= i < reading.flags.len() ==> ((
                    #[trigger] reading.flags[i]).value matches Some(value) ==> at <= value.start)
                &&& reading.rest matches Some(rest) ==> at <= rest
            }
        }),
    decreases text.len() - reader.at,
{
    let at = spec_word_start(text, mentions, reader.at);
    lemma_next_start(text, from, mentions, reader);
    if at < text.len() {
        if let WordStep::Next(next) = spec_word(table, text, mentions, reader, at) {
            lemma_word_next(table, text, mentions, reader, at);
            lemma_sound_word(table, text, from, mentions, reader, at);
            lemma_word_start(text, mentions, next.at);
            lemma_later(table, text, from, mentions, next);
        }
    }
}

/// CL-14. One word, where the caret stands in it or at its end.
proof fn lemma_word_shows(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    reader: Reader,
    caret: int,
)
    requires
        text.len() <= usize::MAX,
        spec_apart(mentions),
        mentions.len() <= usize::MAX,
        spec_reader_ok(text, from, mentions, reader),
        spec_args_ok(table, text, from, mentions, reader.args, reader.at),
        spec_flags_ok(table, text, from, mentions, reader.flags, reader.at),
        reader.at < caret <= text.len(),
        spec_word_start(text, mentions, reader.at) < caret,
        spec_word(
            table,
            text,
            mentions,
            reader,
            spec_word_start(text, mentions, reader.at),
        ) matches WordStep::Next(next) && next.at >= caret,
    ensures
        ({
            let next = spec_word(
                table,
                text,
                mentions,
                reader,
                spec_word_start(text, mentions, reader.at),
            )->Next_0;
            spec_shows(
                text,
                ReadingModel { flags: next.flags, args: next.args, rest: None },
                caret,
                spec_spot_on(table, text.take(caret), mentions, reader).place,
            )
        }),
{
    let cut = text.take(caret);
    let at = spec_word_start(text, mentions, reader.at);
    let next = spec_word(table, text, mentions, reader, at)->Next_0;
    let place = spec_spot_on(table, cut, mentions, reader).place;
    lemma_next_start(text, from, mentions, reader);
    lemma_word_next(table, text, mentions, reader, at);
    lemma_sound_word(table, text, from, mentions, reader, at);
    lemma_part_word_start(text, cut, mentions, reader.at);
    lemma_part_word(table, text, cut, mentions, reader, at);
}

/// CL-14. What a command that is read without a mistake takes completes at
/// every caret in it.
pub(super) proof fn lemma_runs(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    reader: Reader,
    caret: int,
)
    requires
        text.len() <= usize::MAX,
        spec_apart(mentions),
        mentions.len() <= usize::MAX,
        spec_reader_ok(text, from, mentions, reader),
        spec_args_ok(table, text, from, mentions, reader.args, reader.at),
        spec_flags_ok(table, text, from, mentions, reader.flags, reader.at),
        reader.at < caret <= text.len(),
    ensures
        spec_read_on(table, text, mentions, reader) matches Ok(reading) ==> spec_shows(
            text,
            reading,
            caret,
            spec_spot_on(table, text.take(caret), mentions, reader).place,
        ),
    decreases text.len() - reader.at,
{
    let cut = text.take(caret);
    let at = spec_word_start(text, mentions, reader.at);
    lemma_next_start(text, from, mentions, reader);
    lemma_later(table, text, from, mentions, reader);
    lemma_part_word_start(text, cut, mentions, reader.at);
    if let Ok(reading) = spec_read_on(table, text, mentions, reader) {
        if at < caret {
            lemma_part_word(table, text, cut, mentions, reader, at);
            match spec_word(table, text, mentions, reader, at) {
                WordStep::Next(next) => {
                    lemma_sound_word(table, text, from, mentions, reader, at);
                    lemma_args_step(table, text, from, mentions, reader);
                    if next.at < caret {
                        lemma_runs(table, text, from, mentions, next, caret);
                    } else {
                        lemma_word_shows(table, text, from, mentions, reader, caret);
                        lemma_later(table, text, from, mentions, next);
                        lemma_word_start(text, mentions, next.at);
                    }
                },
                _ => {},
            }
        }
    }
}

} // verus!
