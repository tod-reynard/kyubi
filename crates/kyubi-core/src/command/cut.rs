// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the words of a text say of the words of its beginning, and the other
//! way: what stands behind `--` (CL-6), and what completes where a command is
//! cut (CL-14).
use vstd::prelude::*;

#[cfg(verus_only)]
use super::reader::*;
#[cfg(verus_only)]
use super::words::*;
#[cfg(verus_only)]
use super::*;

verus! {

/// Whether `part` is a beginning of `text`, up to `part`'s end.
pub(super) open spec fn spec_part(text: Seq<u8>, part: Seq<u8>) -> bool {
    &&& part.len() <= text.len()
    &&& forall|i: int| 0 <= i < part.len() ==> #[trigger] part[i] == text[i]
}

/// Whether a word that is read up to `at` in a beginning of `text`, which ends
/// at `end`, ends there in the text too.
pub(super) open spec fn spec_within(
    text: Seq<u8>,
    mentions: Seq<Mention>,
    end: int,
    at: int,
) -> bool {
    at < end || at == end && spec_ends(text, mentions, end)
}

pub(super) proof fn lemma_part_word_start(
    text: Seq<u8>,
    part: Seq<u8>,
    mentions: Seq<Mention>,
    at: int,
)
    requires
        spec_part(text, part),
        0 <= at <= part.len(),
    ensures
        ({
            let whole = spec_word_start(text, mentions, at);
            let own = spec_word_start(part, mentions, at);
            own == if whole < part.len() {
                whole
            } else {
                part.len() as int
            }
        }),
    decreases part.len() - at,
{
    lemma_word_start(text, mentions, at);
    if at < part.len() {
        lemma_part_word_start(text, part, mentions, at + 1);
    }
}

proof fn lemma_part_word_end(text: Seq<u8>, part: Seq<u8>, mentions: Seq<Mention>, at: int)
    requires
        spec_part(text, part),
        0 <= at <= part.len(),
    ensures
        ({
            let whole = spec_word_end(text, mentions, at);
            let own = spec_word_end(part, mentions, at);
            own == if whole < part.len() {
                whole
            } else {
                part.len() as int
            }
        }),
    decreases part.len() - at,
{
    lemma_word_end(text, mentions, at);
    if at < part.len() {
        lemma_part_word_end(text, part, mentions, at + 1);
    }
}

proof fn lemma_part_name_end(text: Seq<u8>, part: Seq<u8>, mentions: Seq<Mention>, at: int)
    requires
        spec_part(text, part),
        0 <= at <= part.len(),
    ensures
        ({
            let whole = spec_name_end(text, mentions, at);
            let own = spec_name_end(part, mentions, at);
            own == if whole < part.len() {
                whole
            } else {
                part.len() as int
            }
        }),
    decreases part.len() - at,
{
    lemma_name_end(text, mentions, at);
    if at < part.len() {
        lemma_part_name_end(text, part, mentions, at + 1);
    }
}

proof fn lemma_part_hidden_flag(
    text: Seq<u8>,
    part: Seq<u8>,
    mentions: Seq<Mention>,
    at: int,
    end: int,
)
    requires
        spec_part(text, part),
        0 <= at,
        end <= part.len(),
    ensures
        spec_hidden_flag(text, mentions, at, end) is None ==> spec_hidden_flag(
            part,
            mentions,
            at,
            end,
        ) is None,
        end == text.len() || spec_space(text[end]) ==> spec_hidden_flag(part, mentions, at, end)
            == spec_hidden_flag(text, mentions, at, end),
    decreases end - at,
{
    if at < end {
        lemma_part_hidden_flag(text, part, mentions, at + 1, end);
    }
}

proof fn lemma_part_close(text: Seq<u8>, part: Seq<u8>, mentions: Seq<Mention>, mark: u8, at: int)
    requires
        spec_part(text, part),
        0 <= at,
        mark != b'\\',
    ensures
        spec_close(part, mentions, mark, at) == match spec_close(text, mentions, mark, at) {
            Some(close) => if close < part.len() {
                Some(close)
            } else {
                None
            },
            None => None,
        },
    decreases text.len() - at,
{
    lemma_close(text, mentions, mark, at);
    if at < part.len() {
        lemma_part_close(text, part, mentions, mark, at + 1);
        if at + 2 <= text.len() {
            lemma_part_close(text, part, mentions, mark, at + 2);
        }
    }
}

/// CL-14. Where a value ends in the beginning and in the text.
proof fn lemma_part_value(text: Seq<u8>, part: Seq<u8>, mentions: Seq<Mention>, at: int)
    requires
        spec_part(text, part),
        0 <= at <= part.len(),
    ensures
        ({
            let whole = spec_value(text, mentions, at);
            let own = spec_value(part, mentions, at);
            &&& whole matches ValueEnd::At(end) ==> {
                &&& end <= part.len() ==> own == whole
                &&& end > part.len() && at < part.len() ==> own == ValueEnd::At(part.len() as int)
                    || own is Unclosed
            }
            &&& own matches ValueEnd::At(end) ==> spec_within(
                text,
                mentions,
                part.len() as int,
                end,
            ) ==> own == whole
        }),
{
    let len = part.len() as int;
    lemma_value(text, mentions, at);
    if at < len {
        if spec_quoted(text, mentions, at) {
            lemma_part_close(text, part, mentions, text[at], at + 1);
        } else {
            let end = spec_word_end(text, mentions, at);
            lemma_word_end(text, mentions, at);
            lemma_part_word_end(text, part, mentions, at);
            lemma_part_hidden_flag(text, part, mentions, at, spec_word_end(part, mentions, at));
            if end > len {
                lemma_hidden_flag(text, mentions, at, end);
                lemma_hidden_flag(text, mentions, at, len);
            }
        }
    }
}

/// CL-14. What the same step comes to in the beginning and in the text: the
/// same, where the reader goes on in the beginning; and where a flag's value
/// goes on past the beginning's end, that flag's value, still open.
pub(super) open spec fn spec_same_step(
    text: Seq<u8>,
    part: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    whole: WordStep,
    own: WordStep,
) -> bool {
    let len = part.len() as int;
    &&& whole matches WordStep::Next(next) ==> {
        &&& next.at <= len ==> own == whole
        &&& next.at > len && next.flags.len() > reader.flags.len() ==> (
        next.flags.last().value matches Some(value) ==> value.start < len ==> spec_still_value(
            part,
            reader,
            next.flags.last().flag,
            value.start,
            own,
        ))
    }
    &&& own matches WordStep::Next(next) ==> spec_within(text, mentions, len, next.at) ==> own
        == whole
}

/// CL-14. Whether a word is the value of `flag` from `start` on, which the
/// text's end cuts or which it ends.
pub(super) open spec fn spec_still_value(
    text: Seq<u8>,
    reader: Reader,
    flag: usize,
    start: usize,
    step: WordStep,
) -> bool {
    match step {
        WordStep::Next(next) => {
            &&& next.at == text.len()
            &&& next.args == reader.args
            &&& next.flags.len() > reader.flags.len()
            &&& next.flags.last().flag == flag
            &&& next.flags.last().value matches Some(value) && value.start == start
        },
        WordStep::Wrong(mistake) => mistake.kind == (MistakeKind::UnclosedQuote { flag })
            && mistake.span.start == start,
        WordStep::Rest => false,
    }
}

proof fn lemma_part_with_value(
    text: Seq<u8>,
    part: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    flag: int,
    at: int,
)
    requires
        text.len() <= usize::MAX,
        spec_part(text, part),
        0 <= at <= part.len(),
    ensures
        spec_same_step(
            text,
            part,
            mentions,
            reader,
            spec_with_value(text, mentions, reader, flag, at),
            spec_with_value(part, mentions, reader, flag, at),
        ),
{
    lemma_part_value(text, part, mentions, at);
}

proof fn lemma_part_next_word(
    text: Seq<u8>,
    part: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    flag: int,
    written: Span,
    at: int,
)
    requires
        text.len() <= usize::MAX,
        spec_part(text, part),
        0 <= at <= part.len(),
    ensures
        spec_same_step(
            text,
            part,
            mentions,
            reader,
            spec_with_next_word(text, mentions, reader, flag, written, at),
            spec_with_next_word(part, mentions, reader, flag, written, at),
        ),
{
    let len = part.len() as int;
    let word = spec_word_start(text, mentions, at);
    lemma_word_start(text, mentions, at);
    lemma_part_word_start(text, part, mentions, at);
    if word < text.len() {
        lemma_value(text, mentions, word);
    }
    if word < len {
        lemma_part_with_value(text, part, mentions, reader, flag, word);
    }
}

proof fn lemma_part_short(
    table: TableModel,
    text: Seq<u8>,
    part: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        text.len() <= usize::MAX,
        spec_part(text, part),
        0 <= at <= part.len(),
    ensures
        spec_same_step(
            text,
            part,
            mentions,
            reader,
            spec_short_flags(table, text, mentions, reader, at),
            spec_short_flags(table, part, mentions, reader, at),
        ),
    decreases part.len() - at,
{
    let len = part.len() as int;
    if at < len {
        if !spec_break(text, mentions, at) && !spec_covered(mentions, at) {
            if let Some(flag) = spec_find_short(table.flags, text[at], 0) {
                let written = spec_span(mentions, at, at + 1);
                if table.flags[flag].takes is Nothing {
                    let next = spec_with_bare(reader, flag, at + 1);
                    lemma_part_short(table, text, part, mentions, next, at + 1);
                    lemma_last_bare(table, text, mentions, next, at + 1);
                } else {
                    lemma_part_with_value(text, part, mentions, reader, flag, at + 1);
                    lemma_part_next_word(text, part, mentions, reader, flag, written, at + 1);
                    if at + 1 == len {
                        lemma_word_start(text, mentions, at + 1);
                        lemma_value(text, mentions, spec_word_start(text, mentions, at + 1));
                    }
                }
            }
        }
    } else if at < text.len() && !spec_break(text, mentions, at) {
        lemma_short_moves(table, text, mentions, reader, at);
    }
}

/// Letters that stand at `at` move the reader on.
pub(super) proof fn lemma_short_moves(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        text.len() <= usize::MAX,
        0 <= at < text.len(),
        !spec_break(text, mentions, at),
    ensures
        spec_short_flags(table, text, mentions, reader, at) matches WordStep::Next(next) ==> {
            &&& at < next.at
            &&& next.flags.len() > reader.flags.len()
            &&& next.flags.last().value matches Some(value) ==> value.start > at
        },
{
    if let Some(flag) = spec_find_short(table.flags, text[at], 0) {
        let next = spec_with_bare(reader, flag, at + 1);
        lemma_shape_short(table, text, mentions, next, at + 1);
        lemma_last_bare(table, text, mentions, next, at + 1);
        lemma_shape_value(text, mentions, reader, flag, at + 1);
        lemma_shape_next_word(
            text,
            mentions,
            reader,
            flag,
            spec_span(mentions, at, at + 1),
            at + 1,
        );
        lemma_word_start(text, mentions, at + 1);
    }
}

/// The last of several letters: where no letter follows, it is the one that was
/// given, and else it is new.
proof fn lemma_last_bare(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        text.len() <= usize::MAX,
        0 <= at <= text.len(),
        reader.flags.len() > 0,
        reader.flags.last().value is None,
    ensures
        spec_short_flags(table, text, mentions, reader, at) matches WordStep::Next(next) ==> {
            &&& next.flags.len() >= reader.flags.len()
            &&& next.flags.last().value matches Some(value) ==> next.flags.len()
                > reader.flags.len() && value.start > at
        },
    decreases text.len() - at,
{
    if at < text.len() && !spec_break(text, mentions, at) {
        if let Some(flag) = spec_find_short(table.flags, text[at], 0) {
            lemma_last_bare(table, text, mentions, spec_with_bare(reader, flag, at + 1), at + 1);
            lemma_word_start(text, mentions, at + 1);
        }
    }
}

proof fn lemma_part_long(
    table: TableModel,
    text: Seq<u8>,
    part: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        text.len() <= usize::MAX,
        spec_part(text, part),
        0 <= at,
        at + 2 <= part.len(),
    ensures
        spec_same_step(
            text,
            part,
            mentions,
            reader,
            spec_long_flag(table, text, mentions, reader, at),
            spec_long_flag(table, part, mentions, reader, at),
        ),
{
    let len = part.len() as int;
    let end = spec_name_end(text, mentions, at + 2);
    let own = spec_name_end(part, mentions, at + 2);
    let name = text.subrange(at + 2, end);
    lemma_name_end(text, mentions, at + 2);
    lemma_part_name_end(text, part, mentions, at + 2);
    if own == end {
        assert(part.subrange(at + 2, end) =~= name);
        let written = spec_span(mentions, at, end);
        if let Found::Flag(flag) = spec_find_long(table.flags, name) {
            if end < text.len() {
                lemma_value(text, mentions, end + 1);
            }
            if end < len {
                lemma_part_with_value(text, part, mentions, reader, flag, end + 1);
            }
            lemma_part_next_word(text, part, mentions, reader, flag, written, end);
        }
    } else {
        if let Found::Flag(flag) = spec_find_long(table.flags, name) {
            if end < text.len() {
                lemma_value(text, mentions, end + 1);
            }
            lemma_word_start(text, mentions, end);
            lemma_value(text, mentions, spec_word_start(text, mentions, end));
        }
    }
}

/// CL-14. A word in the beginning and in the text.
pub(super) proof fn lemma_part_word(
    table: TableModel,
    text: Seq<u8>,
    part: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        text.len() <= usize::MAX,
        spec_part(text, part),
        0 <= at < part.len(),
        !spec_break(text, mentions, at),
    ensures
        spec_same_step(
            text,
            part,
            mentions,
            reader,
            spec_word(table, text, mentions, reader, at),
            spec_word(table, part, mentions, reader, at),
        ),
        spec_word(table, text, mentions, reader, at) is Rest ==> spec_word(
            table,
            part,
            mentions,
            reader,
            at,
        ) is Rest || at + 1 == part.len() && spec_everybody(
            table.arguments,
            part,
            mentions,
            reader.args.len() as int,
            at,
        ),
        spec_word(table, text, mentions, reader, at) matches WordStep::Next(next) ==> next.at
            > part.len() && next.args.len() > reader.args.len() ==> spec_word(
            table,
            part,
            mentions,
            reader,
            at,
        ) == WordStep::Next(
            Reader {
                at: part.len() as int,
                args: reader.args.push(spec_span(mentions, at, part.len() as int)),
                ..reader
            },
        ),
{
    let len = part.len() as int;
    lemma_part_word_end(text, part, mentions, at);
    lemma_word_end(text, mentions, at);
    lemma_word_rest(table, text, mentions, reader, at);
    if spec_word(table, text, mentions, reader, at) is Next {
        lemma_word_next(table, text, mentions, reader, at);
    }
    if spec_flag_word(text, mentions, at) {
        if at + 1 == len {
            if text[at + 1] == b'-' && !spec_covered(mentions, at + 1) {
                lemma_long_moves(table, text, mentions, reader, at);
            } else {
                lemma_short_moves(table, text, mentions, reader, at + 1);
            }
        } else if text[at + 1] == b'-' && !spec_covered(mentions, at + 1) {
            lemma_part_long(table, text, part, mentions, reader, at);
        } else {
            lemma_part_short(table, text, part, mentions, reader, at + 1);
        }
    }
}

/// A long flag moves the reader behind its dashes.
pub(super) proof fn lemma_long_moves(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        text.len() <= usize::MAX,
        0 <= at,
        at + 2 <= text.len(),
    ensures
        spec_long_flag(table, text, mentions, reader, at) matches WordStep::Next(next) ==> {
            &&& at + 2 <= next.at
            &&& next.flags.len() > reader.flags.len()
            &&& next.flags.last().value matches Some(value) ==> value.start >= at + 2
        },
{
    let end = spec_name_end(text, mentions, at + 2);
    lemma_shape_long(table, text, mentions, reader, at);
    lemma_name_end(text, mentions, at + 2);
    lemma_word_start(text, mentions, end);
}

/// CL-6. Whether no word of the text is `--` alone.
pub(super) open spec fn spec_undashed(text: Seq<u8>) -> bool {
    forall|i: int|
        0 <= i && i + 1 < text.len() && (i == 0 || spec_space(text[i - 1])) && (#[trigger] text[i])
            == b'-' && text[i + 1] == b'-' ==> i + 2 < text.len() && !spec_space(text[i + 2])
}

/// CL-6. A command without a mistake reads the same where a space follows it,
/// up to its end.
pub(super) proof fn lemma_then_two_dashes(
    table: TableModel,
    text: Seq<u8>,
    whole: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
)
    requires
        whole.len() <= usize::MAX,
        spec_part(whole, text),
        text.len() < whole.len(),
        spec_break(whole, mentions, text.len() as int),
        spec_reader_ok(text, 0, mentions, reader),
        !reader.ended,
        spec_undashed(text),
        spec_read_on(table, text, mentions, reader) matches Ok(reading) && reading.rest is None,
    ensures
        ({
            let given = spec_read_on(table, text, mentions, reader)->Ok_0;
            let next = Reader {
                at: text.len() as int,
                flags: given.flags,
                args: given.args,
                ended: false,
            };
            spec_read_on(table, whole, mentions, reader) == spec_read_on(
                table,
                whole,
                mentions,
                next,
            )
        }),
    decreases text.len() - reader.at,
{
    let at = spec_word_start(text, mentions, reader.at);
    let end = text.len() as int;
    lemma_next_start(text, 0, mentions, reader);
    lemma_word_start(whole, mentions, reader.at);
    lemma_part_word_start(whole, text, mentions, reader.at);
    if at < end {
        lemma_part_word(table, whole, text, mentions, reader, at);
        let next = spec_word(table, text, mentions, reader, at)->Next_0;
        lemma_word_next(table, text, mentions, reader, at);
        lemma_then_two_dashes(table, text, whole, mentions, next);
    } else {
        lemma_same_start(whole, mentions, reader.at, end);
        let next = Reader { at: end, ..reader };
        lemma_same_reader(table, whole, mentions, reader, next);
    }
}

/// Behind white space the next word starts where it starts from before it.
proof fn lemma_same_start(text: Seq<u8>, mentions: Seq<Mention>, one: int, other: int)
    requires
        0 <= one <= other <= text.len(),
        forall|i: int| one <= i < other ==> #[trigger] spec_break(text, mentions, i),
    ensures
        spec_word_start(text, mentions, one) == spec_word_start(text, mentions, other),
    decreases other - one,
{
    if one < other {
        lemma_same_start(text, mentions, one + 1, other);
    }
}

/// Where a reader stands in white space makes no difference.
proof fn lemma_same_reader(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    one: Reader,
    other: Reader,
)
    requires
        0 <= one.at <= text.len(),
        0 <= other.at <= text.len(),
        spec_word_start(text, mentions, one.at) == spec_word_start(text, mentions, other.at),
        one.flags == other.flags,
        one.args == other.args,
        one.ended == other.ended,
    ensures
        spec_read_on(table, text, mentions, one) == spec_read_on(table, text, mentions, other),
{
    let at = spec_word_start(text, mentions, one.at);
    lemma_word_start(text, mentions, one.at);
    lemma_word_start(text, mentions, other.at);
    if at < text.len() {
        if spec_word(table, text, mentions, one, at) is Next {
            lemma_word_next(table, text, mentions, one, at);
        }
    }
}

/// CL-6 and CL-7. What two dashes on their own and the text behind them come
/// to.
proof fn lemma_behind_dashes(table: TableModel, whole: Seq<u8>, next: Reader)
    requires
        0 <= next.at && next.at + 4 < whole.len() <= usize::MAX,
        !next.ended,
        !spec_bare_message(table),
        whole[next.at] == b' ' && whole[next.at + 1] == b'-' && whole[next.at + 2] == b'-',
        whole[next.at + 3] == b' ' && !spec_space(whole[next.at + 4]),
    ensures
        ({
            let start = next.at + 4;
            let said = spec_read_on(table, whole, Seq::empty(), next);
            let done = ReadingModel {
                flags: next.flags,
                args: next.args,
                rest: Some(start as usize),
            };
            &&& table.follows is Nothing ==> (said matches Err(mistake) && mistake.kind is NoPlace
                && mistake.span.start == start)
            &&& !(table.follows is Nothing) && !spec_reason_given(table.follows, next.flags)
                ==> said == Ok::<ReadingModel, Mistake>(done)
            &&& !(table.follows is Nothing) && spec_reason_given(table.follows, next.flags) ==> (
            said matches Err(mistake) && mistake.kind is ReasonTwice && mistake.span.start == start)
        }),
{
    let none = Seq::<Mention>::empty();
    let len = next.at;
    lemma_none(whole);
    let ended = Reader { at: len + 3, ended: true, ..next };
    lemma_word_start_is(whole, none, len, len + 1);
    lemma_two_dashes(whole, none, len + 1);
    assert(spec_word(table, whole, none, next, len + 1) == WordStep::Next(ended));
    assert(spec_read_on(table, whole, none, next) == spec_read_on(table, whole, none, ended));
    lemma_word_start_is(whole, none, len + 3, len + 4);
}

/// CL-6 and CL-7, whole.
pub(super) proof fn lemma_dashes_end(table: TableModel, text: Seq<u8>, behind: Seq<u8>)
    requires
        text.len() + behind.len() + 4 <= usize::MAX,
        spec_needing_nothing(table) == table,
        !spec_bare_message(table),
        behind.len() > 0 && !spec_space(behind[0]),
        spec_read(table, text, 0, Seq::empty()) matches Ok(reading) && reading.rest is None,
        spec_undashed(text),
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
    let none = Seq::<Mention>::empty();
    let whole = text + seq![b' ', b'-', b'-', b' '] + behind;
    let len = text.len() as int;
    let given = spec_read(table, text, 0, none)->Ok_0;
    lemma_none(text);
    lemma_none(whole);
    assert(whole[len] == b' ' && whole[len + 1] == b'-' && whole[len + 2] == b'-' && whole[len + 3]
        == b' ' && whole[len + 4] == behind[0]);
    lemma_then_two_dashes(table, text, whole, none, spec_reader(0));
    let next = Reader { at: len, flags: given.flags, args: given.args, ended: false };
    lemma_behind_dashes(table, whole, next);
    let reading = ReadingModel { rest: Some((len + 4) as usize), ..given };
    lemma_misses_nothing(table, reading);
}

} // verus!
