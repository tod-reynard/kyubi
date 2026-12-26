// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What holds of a [`Reader`](super::Reader) after every word: where it
//! stands, what it was given, and what a mistake says (CL-1, CL-4 and CL-6 to
//! CL-10).
use vstd::prelude::*;

#[cfg(verus_only)]
use super::words::*;
#[cfg(verus_only)]
use super::*;

verus! {

/// Whether a list goes on from another.
pub(super) open spec fn spec_kept<A>(before: Seq<A>, after: Seq<A>) -> bool {
    &&& before.len() <= after.len()
    &&& forall|i: int| 0 <= i < before.len() ==> #[trigger] after[i] == before[i]
}

/// Whether a word that ends at `at` ends there.
pub(super) open spec fn spec_ends(text: Seq<u8>, mentions: Seq<Mention>, at: int) -> bool {
    at == text.len() || spec_break(text, mentions, at)
}

/// What every step of flags leaves of the reader: it stands at a word's end,
/// has the arguments it had, and has the flags it had first.
pub(super) open spec fn spec_shape(
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
    step: WordStep,
) -> bool {
    match step {
        WordStep::Next(next) => {
            &&& at <= next.at <= text.len()
            &&& spec_ends(text, mentions, next.at)
            &&& next.args == reader.args
            &&& next.ended == reader.ended
            &&& spec_kept(reader.flags, next.flags)
        },
        WordStep::Rest => false,
        WordStep::Wrong(_) => true,
    }
}

pub(super) proof fn lemma_shape_value(
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    flag: int,
    at: int,
)
    requires
        0 <= at <= text.len(),
    ensures
        spec_shape(text, mentions, reader, at, spec_with_value(text, mentions, reader, flag, at)),
{
    lemma_value(text, mentions, at);
}

pub(super) proof fn lemma_shape_next_word(
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    flag: int,
    written: Span,
    at: int,
)
    requires
        0 <= at <= text.len(),
    ensures
        spec_shape(
            text,
            mentions,
            reader,
            at,
            spec_with_next_word(text, mentions, reader, flag, written, at),
        ),
{
    lemma_word_start(text, mentions, at);
    lemma_shape_value(text, mentions, reader, flag, spec_word_start(text, mentions, at));
}

pub(super) proof fn lemma_shape_long(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        0 <= at,
        at + 2 <= text.len(),
    ensures
        spec_shape(
            text,
            mentions,
            reader,
            at + 2,
            spec_long_flag(table, text, mentions, reader, at),
        ),
{
    let end = spec_name_end(text, mentions, at + 2);
    let written = spec_span(mentions, at, end);
    lemma_name_end(text, mentions, at + 2);
    if let Found::Flag(flag) = spec_find_long(table.flags, text.subrange(at + 2, end)) {
        if end < text.len() && text[end] == b'=' {
            lemma_shape_value(text, mentions, reader, flag, end + 1);
        } else {
            lemma_shape_next_word(text, mentions, reader, flag, written, end);
        }
    }
}

pub(super) proof fn lemma_shape_short(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        0 <= at <= text.len(),
    ensures
        spec_shape(text, mentions, reader, at, spec_short_flags(table, text, mentions, reader, at)),
    decreases text.len() - at,
{
    if at < text.len() && !spec_break(text, mentions, at) {
        if let Some(flag) = spec_find_short(table.flags, text[at], 0) {
            if table.flags[flag].takes is Nothing {
                lemma_shape_short(
                    table,
                    text,
                    mentions,
                    spec_with_bare(reader, flag, at + 1),
                    at + 1,
                );
            } else {
                if at + 1 < text.len() {
                    lemma_shape_value(text, mentions, reader, flag, at + 1);
                }
                lemma_shape_next_word(
                    text,
                    mentions,
                    reader,
                    flag,
                    spec_span(mentions, at, at + 1),
                    at + 1,
                );
            }
        }
    }
}

/// What a word is that the reader goes on behind, and where it goes on: `--`,
/// flags or an argument.
pub(super) proof fn lemma_word_next(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        0 <= at < text.len(),
        !spec_break(text, mentions, at),
        spec_word(table, text, mentions, reader, at) is Next,
    ensures
        ({
            let next = spec_word(table, text, mentions, reader, at)->Next_0;
            let end = spec_word_end(text, mentions, at);
            &&& at < next.at <= text.len()
            &&& spec_ends(text, mentions, next.at)
            &&& spec_kept(reader.flags, next.flags)
            &&& spec_kept(reader.args, next.args)
            &&& !reader.ended && !spec_bare_message(table)
            &&& spec_ends_flags(text, mentions, at) ==> next == (Reader {
                at: at + 2,
                ended: true,
                ..reader
            })
            &&& spec_flag_word(text, mentions, at) && !spec_ends_flags(text, mentions, at)
                ==> next.args == reader.args && !next.ended
            &&& !spec_flag_word(text, mentions, at) ==> {
                &&& spec_is_argument(table.arguments, text[at]) || spec_everybody(
                    table.arguments,
                    text,
                    mentions,
                    reader.args.len() as int,
                    at,
                )
                &&& spec_takes_more(table.arguments, reader.args.len() as int)
                &&& next == (Reader {
                    at: end,
                    args: reader.args.push(spec_span(mentions, at, end)),
                    ..reader
                })
            }
        }),
{
    lemma_word_end(text, mentions, at);
    if spec_flag_word(text, mentions, at) && !spec_ends_flags(text, mentions, at) {
        if text[at + 1] == b'-' && !spec_covered(mentions, at + 1) {
            lemma_shape_long(table, text, mentions, reader, at);
        } else {
            lemma_shape_short(table, text, mentions, reader, at + 1);
        }
    }
}

/// What a word is that starts the message or the reason.
pub(super) proof fn lemma_word_rest(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        0 <= at < text.len(),
    ensures
        spec_word(table, text, mentions, reader, at) is Rest <==> !(table.follows is Nothing) && (
        reader.ended || spec_bare_message(table) || !spec_flag_word(text, mentions, at)
            && !spec_is_argument(table.arguments, text[at]) && !spec_everybody(
            table.arguments,
            text,
            mentions,
            reader.args.len() as int,
            at,
        )),
{
    if spec_flag_word(text, mentions, at) {
        if text[at + 1] != b'-' || spec_covered(mentions, at + 1) {
            lemma_shape_short(table, text, mentions, reader, at + 1);
        }
    }
}

/// What was read stays in front.
pub(super) proof fn lemma_read_keeps(
    table: TableModel,
    text: Seq<u8>,
    mentions: Seq<Mention>,
    reader: Reader,
)
    requires
        0 <= reader.at <= text.len(),
    ensures
        spec_read_on(table, text, mentions, reader) matches Ok(reading) ==> spec_kept(
            reader.flags,
            reading.flags,
        ) && spec_kept(reader.args, reading.args),
    decreases text.len() - reader.at,
{
    let at = spec_word_start(text, mentions, reader.at);
    lemma_word_start(text, mentions, reader.at);
    if at < text.len() {
        if let WordStep::Next(next) = spec_word(table, text, mentions, reader, at) {
            lemma_word_next(table, text, mentions, reader, at);
            lemma_read_keeps(table, text, mentions, next);
        }
    }
}

/// CL-10. Whether a character may start at `at` in a text that starts one
/// behind every byte of ASCII, and at `from`.
pub(super) open spec fn spec_edge(text: Seq<u8>, from: int, at: int) -> bool {
    at == from || 1 <= at <= text.len() && text[at - 1] < 0x80u8 || spec_boundary(text, at)
}

/// CL-6. What the argument is that `count` others stand before.
pub(super) open spec fn spec_arg_ok(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    arg: Span,
    count: int,
) -> bool {
    &&& from <= arg.start < arg.end <= text.len()
    &&& spec_is_argument(table.arguments, text[arg.start as int]) || spec_everybody(
        table.arguments,
        text,
        mentions,
        count,
        arg.start as int,
    )
    &&& !spec_break(text, mentions, arg.start as int)
    &&& arg.start == from || spec_break(text, mentions, arg.start - 1)
    &&& arg.end == spec_word_end(text, mentions, arg.start as int)
    &&& arg == spec_span(mentions, arg.start as int, arg.end as int)
}

/// CL-6. What the arguments up to `upto` are.
pub(super) open spec fn spec_args_ok(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    args: Seq<Span>,
    upto: int,
) -> bool {
    &&& forall|i: int|
        0 <= i < args.len() ==> spec_arg_ok(table, text, from, mentions, #[trigger] args[i], i)
            && args[i].end <= upto
    &&& forall|i: int, j: int|
        0 <= i < j < args.len() ==> (#[trigger] args[i]).end < (#[trigger] args[j]).start
    &&& args.len() == 0 || match table.arguments {
        Arguments::None => false,
        Arguments::People { most, .. } | Arguments::Rooms { most, .. } => most matches Some(most)
            ==> args.len() <= most,
    }
}

/// Where a reader may stand: at the text's start with nothing read, or behind
/// it at a word's end.
pub(super) open spec fn spec_reader_ok(
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    reader: Reader,
) -> bool {
    &&& 0 <= from <= reader.at <= text.len()
    &&& reader.at == from && reader.flags.len() == 0 && reader.args.len() == 0 && !reader.ended
        || reader.at > from && spec_ends(text, mentions, reader.at)
}

/// Where the next word starts: at the text's start or behind white space.
pub(super) proof fn lemma_next_start(
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    reader: Reader,
)
    requires
        spec_reader_ok(text, from, mentions, reader),
    ensures
        ({
            let at = spec_word_start(text, mentions, reader.at);
            &&& reader.at <= at <= text.len()
            &&& at < text.len() ==> !spec_break(text, mentions, at) && (at == reader.at && at
                == from && reader.flags.len() == 0 && reader.args.len() == 0 && !reader.ended || at
                > reader.at && spec_break(text, mentions, at - 1))
        }),
{
    lemma_word_start(text, mentions, reader.at);
}

/// CL-6. A word more keeps the arguments right.
pub(super) proof fn lemma_args_step(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    reader: Reader,
)
    requires
        text.len() <= usize::MAX,
        spec_reader_ok(text, from, mentions, reader),
        spec_args_ok(table, text, from, mentions, reader.args, reader.at),
        spec_word_start(text, mentions, reader.at) < text.len(),
        spec_word(
            table,
            text,
            mentions,
            reader,
            spec_word_start(text, mentions, reader.at),
        ) is Next,
    ensures
        ({
            let at = spec_word_start(text, mentions, reader.at);
            let next = spec_word(table, text, mentions, reader, at)->Next_0;
            &&& spec_reader_ok(text, from, mentions, next)
            &&& spec_args_ok(table, text, from, mentions, next.args, next.at)
            &&& reader.at < next.at
        }),
{
    let at = spec_word_start(text, mentions, reader.at);
    lemma_next_start(text, from, mentions, reader);
    let next = spec_word(table, text, mentions, reader, at)->Next_0;
    lemma_word_next(table, text, mentions, reader, at);
    if !spec_flag_word(text, mentions, at) {
        let arg = spec_span(mentions, at, next.at);
    }
}

/// CL-6 and CL-7. What a command that is read without a mistake was given: its
/// arguments, and where its message or its reason starts.
pub(super) proof fn lemma_args_read(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    reader: Reader,
)
    requires
        text.len() <= usize::MAX,
        spec_reader_ok(text, from, mentions, reader),
        spec_args_ok(table, text, from, mentions, reader.args, reader.at),
    ensures
        spec_read_on(table, text, mentions, reader) matches Ok(reading) ==> {
            &&& spec_args_ok(table, text, from, mentions, reading.args, text.len() as int)
            &&& reading.rest matches Some(rest) ==> {
                &&& reader.at <= rest < text.len()
                &&& !(table.follows is Nothing)
                &&& rest == from || spec_break(text, mentions, rest - 1)
                &&& !spec_break(text, mentions, rest as int)
                &&& spec_args_ok(table, text, from, mentions, reading.args, rest as int)
                &&& forall|i: int|
                    0 <= i < reading.args.len() ==> (#[trigger] reading.args[i]).end < rest
            }
        },
    decreases text.len() - reader.at,
{
    let at = spec_word_start(text, mentions, reader.at);
    lemma_next_start(text, from, mentions, reader);
    if at < text.len() {
        lemma_word_rest(table, text, mentions, reader, at);
        match spec_word(table, text, mentions, reader, at) {
            WordStep::Next(next) => {
                lemma_args_step(table, text, from, mentions, reader);
                lemma_args_read(table, text, from, mentions, next);
            },
            WordStep::Rest => {},
            WordStep::Wrong(_) => {},
        }
    }
}

/// CL-4. What the value of a flag is.
pub(super) open spec fn spec_value_ok(
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    value: Span,
) -> bool {
    &&& from + 2 <= value.start <= value.end <= text.len()
    &&& spec_value(text, mentions, value.start as int) == ValueEnd::At(value.end as int)
    &&& value == spec_span(mentions, value.start as int, value.end as int)
    &&& text[value.start - 1] < 0x80u8
    &&& value.start < value.end && !spec_covered(mentions, value.start as int) && (
    text[value.start as int] == b'-' || spec_looks(text, mentions, value.start as int))
        ==> !spec_space(text[value.start - 1])
}

/// CL-4. What a flag given is.
pub(super) open spec fn spec_given_ok(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    given: Given,
) -> bool {
    &&& table.flags.len() <= usize::MAX ==> given.flag < table.flags.len() && (given.value is None
        <==> table.flags[given.flag as int].takes is Nothing)
    &&& given.value matches Some(value) ==> spec_value_ok(text, from, mentions, value)
}

/// CL-4 and CL-8. What the flags given up to `upto` are.
pub(super) open spec fn spec_flags_ok(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    flags: Seq<Given>,
    upto: int,
) -> bool {
    &&& forall|i: int|
        0 <= i < flags.len() ==> spec_given_ok(table, text, from, mentions, #[trigger] flags[i])
            && (flags[i].value matches Some(value) ==> value.end <= upto)
    &&& forall|i: int, j: int|
        0 <= i < j < flags.len() && (#[trigger] flags[i]).flag == (#[trigger] flags[j]).flag
            && table.flags.len() <= usize::MAX ==> !(table.flags[flags[i].flag as int].takes is One)
}

/// CL-9 and CL-10. What a mistake says, as
/// [`lemma_cl9_what_a_mistake_says`](super::lemma_cl9_what_a_mistake_says)
/// states it, and that its span cuts no character.
pub(super) open spec fn spec_mistake_ok(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    mistake: Mistake,
) -> bool {
    let start = mistake.span.start as int;
    let end = mistake.span.end as int;
    &&& from <= start < end <= text.len()
    &&& spec_edge(text, from, start)
    &&& spec_edge(text, from, end)
    &&& !(mistake.kind is Malformed || mistake.kind is MissingArguments
        || mistake.kind is MissingMessage || mistake.kind is MissingReason)
    &&& table.flags.len() <= usize::MAX ==> match mistake.kind {
        MistakeKind::UnknownFlag => !(mistake.span.holds is Text) || if text[start] == b'-' && end
            >= start + 2 && text[start + 1] == b'-' {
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
        MistakeKind::MissingValue { flag } => flag < table.flags.len() && !(
        table.flags[flag as int].takes is Nothing) && forall|i: int|
            end <= i < text.len() ==> spec_space(#[trigger] text[i]),
        MistakeKind::UnwantedValue { flag } => flag < table.flags.len()
            && table.flags[flag as int].takes is Nothing && end < text.len() && text[end] == b'=',
        MistakeKind::RepeatedFlag { flag } => flag < table.flags.len()
            && table.flags[flag as int].takes is One,
        MistakeKind::DashValue { flag } => flag < table.flags.len() && !(
        table.flags[flag as int].takes is Nothing) && !spec_covered(mentions, start) && (text[start]
            == b'-' || spec_looks(text, mentions, start)) && (spec_space(text[start - 1])
            || spec_behind_wide(text, start)),
        MistakeKind::UnclosedQuote { flag } => flag < table.flags.len() && !(
        table.flags[flag as int].takes is Nothing) && start > from && (text[start] == b'"'
            || text[start] == b'\'') && end == text.len() && forall|i: int|
            start < i < end && (#[trigger] text[i]) == text[start] && !spec_covered(mentions, i)
                ==> text[i - 1] == b'\\',
        MistakeKind::TextBehindQuote { flag } => flag < table.flags.len() && !(
        table.flags[flag as int].takes is Nothing) && (text[start - 1] == b'"' || text[start - 1]
            == b'\''),
        MistakeKind::FlagInReason => table.follows is Reason && spec_looks(text, mentions, start)
            && (start == from || spec_space(text[start - 1]) || spec_behind_wide(text, start)),
        MistakeKind::ReasonTwice { flag } => flag < table.flags.len() && (
        table.follows matches Follows::Reason { flag: Some(named), .. } && named == flag) && start
            > from && spec_space(text[start - 1]) && end == text.len(),
        MistakeKind::TooMany => match table.arguments {
            Arguments::None => false,
            Arguments::People { most, .. } => most is Some && text[start] == b'@',
            Arguments::Rooms { most, .. } => most is Some && (text[start] == b'#' || text[start]
                == b'!'),
        },
        MistakeKind::NoPlace => table.follows is Nothing && (start == from || spec_space(
            text[start - 1],
        )),
        _ => false,
    }
}

/// Whether a mistake is one of a flag or its value.
pub(super) open spec fn spec_of_a_flag(kind: MistakeKind) -> bool {
    !(kind is FlagInReason || kind is ReasonTwice || kind is TooMany || kind is NoPlace)
}

/// What a step of flags leaves: flags that are right, of which only the last
/// that is new may have a value, which ends where the reader goes on; or a
/// mistake that says what is true.
pub(super) open spec fn spec_sound(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
    step: WordStep,
) -> bool {
    match step {
        WordStep::Next(next) => {
            &&& spec_flags_ok(table, text, from, mentions, next.flags, next.at)
            &&& forall|i: int|
                reader.flags.len() <= i < next.flags.len() ==> ((
                #[trigger] next.flags[i]).value matches Some(value) ==> i == next.flags.len() - 1
                    && at <= value.start && value.end == next.at)
        },
        WordStep::Rest => false,
        WordStep::Wrong(mistake) => spec_mistake_ok(table, text, from, mentions, mistake)
            && spec_of_a_flag(mistake.kind),
    }
}

/// Whether the reader may take one more `flag`.
pub(super) open spec fn spec_may(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    reader: Reader,
    flag: int,
    at: int,
) -> bool {
    &&& 0 <= flag < table.flags.len()
    &&& spec_flags_ok(table, text, from, mentions, reader.flags, at)
    &&& !spec_repeats(table, reader, flag)
}

/// One flag more.
pub(super) proof fn lemma_push(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    reader: Reader,
    flag: int,
    given: Given,
    at: int,
    next: int,
)
    requires
        spec_may(table, text, from, mentions, reader, flag, at),
        given.flag == flag as usize,
        spec_given_ok(table, text, from, mentions, given),
        given.value matches Some(value) ==> value.end <= next,
        at <= next,
    ensures
        spec_flags_ok(table, text, from, mentions, reader.flags.push(given), next),
{
    lemma_was_given(reader.flags, flag);
    let flags = reader.flags.push(given);
}

pub(super) proof fn lemma_sound_value(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    reader: Reader,
    flag: int,
    at: int,
)
    requires
        text.len() <= usize::MAX,
        0 <= from,
        from + 2 <= at <= text.len(),
        spec_may(table, text, from, mentions, reader, flag, at),
        !(table.flags[flag].takes is Nothing),
        text[at - 1] < 0x80u8,
        at < text.len() && !spec_covered(mentions, at) && (text[at] == b'-' || spec_looks(
            text,
            mentions,
            at,
        )) ==> !spec_space(text[at - 1]),
    ensures
        spec_sound(
            table,
            text,
            from,
            mentions,
            reader,
            at,
            spec_with_value(text, mentions, reader, flag, at),
        ),
{
    lemma_value(text, mentions, at);
    match spec_value(text, mentions, at) {
        ValueEnd::At(end) => {
            let given = Given { flag: flag as usize, value: Some(spec_span(mentions, at, end)) };
            lemma_push(table, text, from, mentions, reader, flag, given, at, end);
        },
        ValueEnd::Unclosed => {
            lemma_close(text, mentions, text[at], at + 1);
        },
        ValueEnd::Behind(behind) => {
            lemma_word_end(text, mentions, behind);
        },
        ValueEnd::Flag(hidden) => {
            lemma_word_end(text, mentions, hidden);
        },
    }
}

pub(super) proof fn lemma_sound_next_word(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    reader: Reader,
    flag: int,
    start: int,
    at: int,
)
    requires
        text.len() <= usize::MAX,
        0 <= from,
        from + 1 <= at <= text.len(),
        spec_ends(text, mentions, at),
        spec_may(table, text, from, mentions, reader, flag, at),
        !(table.flags[flag].takes is Nothing),
        from <= start < at,
        spec_edge(text, from, start),
        spec_edge(text, from, at),
    ensures
        spec_sound(
            table,
            text,
            from,
            mentions,
            reader,
            at,
            spec_with_next_word(text, mentions, reader, flag, spec_span(mentions, start, at), at),
        ),
{
    let word = spec_word_start(text, mentions, at);
    lemma_word_start(text, mentions, at);
    if word < text.len() {
        assert(spec_break(text, mentions, word - 1));
        lemma_word_end(text, mentions, word);
        if !(text[word] == b'-' && !spec_covered(mentions, word) || spec_looks(
            text,
            mentions,
            word,
        )) {
            lemma_sound_value(table, text, from, mentions, reader, flag, word);
        }
    } else {
        assert forall|i: int| at <= i < text.len() implies spec_space(#[trigger] text[i]) by {
            assert(spec_break(text, mentions, i));
        }
    }
}

pub(super) proof fn lemma_sound_long(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        text.len() <= usize::MAX,
        spec_apart(mentions),
        mentions.len() <= usize::MAX,
        0 <= from <= at,
        at + 2 <= text.len(),
        text[at] == b'-',
        text[at + 1] == b'-',
        spec_edge(text, from, at),
        spec_flags_ok(table, text, from, mentions, reader.flags, at),
    ensures
        spec_sound(
            table,
            text,
            from,
            mentions,
            reader,
            at,
            spec_long_flag(table, text, mentions, reader, at),
        ),
{
    let end = spec_name_end(text, mentions, at + 2);
    let written = spec_span(mentions, at, end);
    let name = text.subrange(at + 2, end);
    lemma_name_end(text, mentions, at + 2);
    lemma_find_long(table.flags, name);
    let joined = end < text.len() && text[end] == b'=';
    if written.holds is Text {
        if let Found::Flag(flag) = spec_find_long(table.flags, name) {
            if table.flags[flag].takes is Nothing {
                if !joined {
                    let given = Given { flag: flag as usize, value: None };
                }
            } else if !spec_repeats(table, reader, flag) {
                if joined {
                    lemma_sound_value(table, text, from, mentions, reader, flag, end + 1);
                } else {
                    lemma_sound_next_word(table, text, from, mentions, reader, flag, at, end);
                }
            }
        }
    }
}

pub(super) proof fn lemma_sound_short(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        text.len() <= usize::MAX,
        spec_apart(mentions),
        mentions.len() <= usize::MAX,
        0 <= from < at <= text.len(),
        text[at - 1] < 0x80u8,
        spec_flags_ok(table, text, from, mentions, reader.flags, at),
    ensures
        spec_sound(
            table,
            text,
            from,
            mentions,
            reader,
            at,
            spec_short_flags(table, text, mentions, reader, at),
        ),
    decreases text.len() - at,
{
    if at < text.len() && !spec_break(text, mentions, at) {
        lemma_word_end(text, mentions, at);
        if spec_covered(mentions, at) {
            let end = spec_word_end(text, mentions, at);
            if spec_span(mentions, at, end).holds is Text {
                lemma_text_uncovered(mentions, at, end, at);
            }
        } else {
            lemma_find_short(table.flags, text[at], 0);
            lemma_char_end(text, at + 1);
            if let Some(flag) = spec_find_short(table.flags, text[at], 0) {
                if table.flags[flag].takes is Nothing {
                    let given = Given { flag: flag as usize, value: None };
                    let next = spec_with_bare(reader, flag, at + 1);
                    lemma_sound_short(table, text, from, mentions, next, at + 1);
                    lemma_shape_short(table, text, mentions, next, at + 1);
                } else if !spec_repeats(table, reader, flag) {
                    if at + 1 < text.len() && !spec_break(text, mentions, at + 1) {
                        lemma_sound_value(table, text, from, mentions, reader, flag, at + 1);
                    } else {
                        lemma_sound_next_word(
                            table,
                            text,
                            from,
                            mentions,
                            reader,
                            flag,
                            at,
                            at + 1,
                        );
                    }
                }
            }
        }
    }
}

/// CL-9. What a word that is a mistake says, and the flags of one that is
/// none.
pub(super) proof fn lemma_sound_word(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    reader: Reader,
    at: int,
)
    requires
        text.len() <= usize::MAX,
        spec_apart(mentions),
        mentions.len() <= usize::MAX,
        0 <= from <= reader.at <= at < text.len(),
        !spec_break(text, mentions, at),
        at == from || spec_break(text, mentions, at - 1),
        spec_flags_ok(table, text, from, mentions, reader.flags, reader.at),
    ensures
        match spec_word(table, text, mentions, reader, at) {
            WordStep::Next(next) => {
                &&& spec_flags_ok(table, text, from, mentions, next.flags, next.at)
                &&& forall|i: int|
                    reader.flags.len() <= i < next.flags.len() ==> ((
                    #[trigger] next.flags[i]).value matches Some(value) ==> i == next.flags.len()
                        - 1 && at <= value.start && value.end == next.at)
            },
            WordStep::Rest => !(table.follows is Nothing),
            WordStep::Wrong(mistake) => {
                &&& spec_mistake_ok(table, text, from, mentions, mistake)
                &&& !(mistake.kind is FlagInReason) && !(mistake.kind is ReasonTwice)
                &&& spec_of_a_flag(mistake.kind) ==> spec_flag_word(text, mentions, at)
            },
        },
{
    lemma_word_end(text, mentions, at);
    if !reader.ended && !spec_bare_message(table) && spec_flag_word(text, mentions, at) {
        if !spec_ends_flags(text, mentions, at) {
            if text[at + 1] == b'-' && !spec_covered(mentions, at + 1) {
                lemma_sound_long(table, text, from, mentions, reader, at);
            } else {
                lemma_sound_short(table, text, from, mentions, reader, at + 1);
            }
        }
    }
}

/// CL-8. What a flag found in a reason is.
pub(super) proof fn lemma_flag_in(text: Seq<u8>, mentions: Seq<Mention>, at: int)
    requires
        0 <= at <= text.len(),
    ensures
        spec_flag_in(text, mentions, at) matches Some(flag) ==> {
            &&& at <= flag < text.len()
            &&& spec_looks(text, mentions, flag)
            &&& flag == at || spec_break(text, mentions, flag - 1) || spec_behind_wide(text, flag)
        },
    decreases text.len() - at,
{
    let word = spec_word_start(text, mentions, at);
    lemma_word_start(text, mentions, at);
    lemma_value(text, mentions, word);
    lemma_plain_value(text, mentions, word);
    if word < text.len() && !spec_looks(text, mentions, word) {
        let end = match spec_value(text, mentions, word) {
            ValueEnd::At(end) => end,
            _ => match spec_plain_value(text, mentions, word) {
                ValueEnd::At(end) => end,
                _ => at,
            },
        };
        if at < end {
            lemma_flag_in(text, mentions, end);
        }
    }
}

/// CL-4, CL-8 and CL-9. The flags of a command that is read without a mistake,
/// or its mistake.
pub(super) proof fn lemma_sound_read(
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
        spec_flags_ok(table, text, from, mentions, reader.flags, reader.at),
    ensures
        match spec_read_on(table, text, mentions, reader) {
            Ok(reading) => {
                &&& spec_flags_ok(table, text, from, mentions, reading.flags, text.len() as int)
                &&& reading.rest matches Some(rest) ==> {
                    &&& forall|i: int|
                        0 <= i < reading.flags.len() ==> ((
                        #[trigger] reading.flags[i]).value matches Some(value) ==> value.end < rest)
                    &&& !spec_reason_given(table.follows, reading.flags)
                }
            },
            Err(mistake) => spec_mistake_ok(table, text, from, mentions, mistake),
        },
    decreases text.len() - reader.at,
{
    let at = spec_word_start(text, mentions, reader.at);
    lemma_next_start(text, from, mentions, reader);
    if at < text.len() {
        lemma_sound_word(table, text, from, mentions, reader, at);
        match spec_word(table, text, mentions, reader, at) {
            WordStep::Next(next) => {
                lemma_word_next(table, text, mentions, reader, at);
                lemma_sound_read(table, text, from, mentions, next);
            },
            WordStep::Rest => {
                if spec_reason_given(table.follows, reader.flags) {
                    lemma_was_given(reader.flags, spec_reason_flag(table.follows)->0 as int);
                }
                lemma_flag_in(text, mentions, at);
                if let Some(flag) = spec_flag_in(text, mentions, at) {
                    lemma_word_end(text, mentions, flag);
                }
            },
            WordStep::Wrong(_) => {},
        }
    }
}

/// CL-1. The reader before the first word is right.
pub(super) proof fn lemma_reader(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
)
    requires
        0 <= from <= text.len(),
    ensures
        spec_reader_ok(text, from, mentions, spec_reader(from)),
        spec_args_ok(table, text, from, mentions, spec_reader(from).args, from),
        spec_flags_ok(table, text, from, mentions, spec_reader(from).flags, from),
{
}

/// CL-1 and CL-4 to CL-10. What reading a whole text comes to.
pub(super) proof fn lemma_read_whole(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
)
    requires
        0 <= from <= text.len() <= usize::MAX,
        spec_apart(mentions),
        mentions.len() <= usize::MAX,
    ensures
        match spec_read_on(table, text, mentions, spec_reader(from)) {
            Ok(reading) => {
                &&& spec_args_ok(table, text, from, mentions, reading.args, text.len() as int)
                &&& spec_flags_ok(table, text, from, mentions, reading.flags, text.len() as int)
                &&& reading.rest matches Some(rest) ==> from <= rest < text.len()
            },
            Err(mistake) => spec_mistake_ok(table, text, from, mentions, mistake),
        },
{
    lemma_args_read(table, text, from, mentions, spec_reader(from));
    lemma_sound_read(table, text, from, mentions, spec_reader(from));
}

} // verus!
