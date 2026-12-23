// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Commands built of their parts, without a mention: letters together and
//! apart (CL-3), the ways to give a value (CL-4), and any text as one (CL-5,
//! CL-12).
use vstd::prelude::*;

#[cfg(verus_only)]
use super::words::*;
#[cfg(verus_only)]
use super::*;

verus! {

/// No mentions.
pub(super) open spec fn spec_none() -> Seq<Mention> {
    Seq::empty()
}

/// Where nothing is mentioned, white space parts words, and a span holds text.
pub(super) proof fn lemma_none(text: Seq<u8>)
    ensures
        spec_fits(text.len() as int, spec_none()),
        spec_apart(spec_none()),
        forall|at: int| !#[trigger] spec_covered(spec_none(), at),
        forall|at: int| #[trigger]
            spec_break(text, spec_none(), at) <==> 0 <= at < text.len() && spec_space(text[at]),
        forall|start: int, end: int| (#[trigger] spec_span(spec_none(), start, end)).holds is Text,
{
}

/// CL-21. A command that needs nothing misses nothing.
pub(super) proof fn lemma_misses_nothing(table: TableModel, reading: ReadingModel)
    requires
        spec_needing_nothing(table) == table,
    ensures
        spec_missing(table, reading) is None,
{
}

/// The reader once the only flag of a command was given, with its value.
pub(super) open spec fn spec_given_one(text: Seq<u8>, flag: int, start: int) -> Reader {
    Reader {
        at: text.len() as int,
        flags: seq![spec_valued(flag as usize, start as usize, text.len() as usize)],
        args: Seq::empty(),
        ended: false,
    }
}

/// CL-4. A command that is one flag and its value.
pub(super) proof fn lemma_read_one(table: TableModel, text: Seq<u8>, flag: int, start: int)
    requires
        0 < text.len() <= usize::MAX,
        !spec_space(text[0]),
        spec_needing_nothing(table) == table,
        spec_word(table, text, spec_none(), spec_reader(0), 0) == WordStep::Next(
            spec_given_one(text, flag, start),
        ),
    ensures
        spec_read(table, text, 0, spec_none()) == spec_got(
            seq![spec_valued(flag as usize, start as usize, text.len() as usize)],
            Seq::empty(),
            None,
        ),
{
    let next = spec_given_one(text, flag, start);
    let reading = ReadingModel { flags: next.flags, args: next.args, rest: None };
    assert(spec_read_on(table, text, spec_none(), next) == Ok::<ReadingModel, Mistake>(reading));
}

/// CL-2 and CL-4. `--name`, then `=` or a space, then a value up to the text's
/// end.
pub(super) proof fn lemma_long_one(
    table: TableModel,
    text: Seq<u8>,
    flag: int,
    name: Seq<u8>,
    joint: u8,
)
    requires
        joint == b'=' || joint == b' ',
        name.len() + 3 < text.len() <= usize::MAX,
        table.flags.len() <= usize::MAX,
        spec_needing_nothing(table) == table,
        text[0] == b'-',
        text[1] == b'-',
        text.subrange(2, name.len() as int + 2) == name,
        text[name.len() as int + 2] == joint,
        spec_find_long(table.flags, name) == Found::Flag(flag),
        !(table.flags[flag].takes is Nothing),
        forall|i: int| 0 <= i < name.len() ==> !spec_space(#[trigger] name[i]) && name[i] != b'=',
        spec_value(text, spec_none(), name.len() as int + 3) == ValueEnd::At(text.len() as int),
        !spec_space(text[name.len() as int + 3]),
        text[name.len() as int + 3] < 0x80u8,
        text[name.len() as int + 3] != b'-',
    ensures
        spec_read(table, text, 0, spec_none()) == spec_got(
            seq![spec_valued(flag as usize, (name.len() + 3) as usize, text.len() as usize)],
            Seq::empty(),
            None,
        ),
{
    let end = name.len() as int + 2;
    let start = end + 1;
    assert forall|i: int| 2 <= i < end implies !spec_space(#[trigger] text[i]) && text[i]
        != b'=' by {
        assert(name[i - 2] == text[i]);
    }
    lemma_name_end_is(text, spec_none(), 2, end);
    lemma_two_dashes(text, spec_none(), 0);
    if joint == b' ' {
        lemma_word_start_is(text, spec_none(), end, start);
    }
    lemma_read_one(table, text, flag, start);
}

/// CL-3 and CL-4. `-` and a letter, then a value up to the text's end, at once
/// or behind a space.
pub(super) proof fn lemma_short_one(
    table: TableModel,
    text: Seq<u8>,
    flag: int,
    letter: u8,
    start: int,
)
    requires
        start == 2 || start == 3 && text[2] == b' ',
        start < text.len() <= usize::MAX,
        table.flags.len() <= usize::MAX,
        spec_needing_nothing(table) == table,
        text[0] == b'-',
        text[1] == letter,
        spec_find_short(table.flags, letter, 0) == Some(flag),
        !(table.flags[flag].takes is Nothing),
        spec_value(text, spec_none(), start) == ValueEnd::At(text.len() as int),
        !spec_space(text[start]),
        text[start] < 0x80u8,
        text[start] != b'-',
    ensures
        spec_read(table, text, 0, spec_none()) == spec_got(
            seq![spec_valued(flag as usize, start as usize, text.len() as usize)],
            Seq::empty(),
            None,
        ),
{
    if start == 3 {
        lemma_word_start_is(text, spec_none(), 2, 3);
    }
    lemma_read_one(table, text, flag, start);
}

/// CL-4. A value of printed characters of ASCII is the rest of the text.
pub(super) proof fn lemma_printed_value(text: Seq<u8>, at: int)
    requires
        1 <= at < text.len(),
        0x20u8 <= text[at - 1] <= 0x7eu8,
        forall|i: int| at <= i < text.len() ==> 0x21u8 <= (#[trigger] text[i]) <= 0x7eu8,
        text[at] != b'"' && text[at] != b'\'',
    ensures
        spec_value(text, spec_none(), at) == ValueEnd::At(text.len() as int),
{
    let end = text.len() as int;
    lemma_word_end_is(text, spec_none(), at, end);
    lemma_hidden_flag(text, spec_none(), at, end);
}

/// CL-4, each way.
pub(super) proof fn lemma_each_way(
    table: TableModel,
    flag: int,
    name: Seq<u8>,
    letter: u8,
    value: Seq<u8>,
    text: Seq<u8>,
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
        text == seq![b'-', b'-'] + name + seq![b'='] + value || text == seq![b'-', b'-'] + name
            + seq![b' '] + value || text == seq![b'-', letter] + value || text == seq![
            b'-',
            letter,
            b' ',
        ] + value,
    ensures
        spec_read(table, text, 0, spec_none()) == spec_got(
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
    let start = text.len() as int - value.len();
    lemma_printed_value(text, start);
    if text == seq![b'-', letter] + value {
        lemma_short_one(table, text, flag, letter, 2);
    } else if text == seq![b'-', letter, b' '] + value {
        lemma_short_one(table, text, flag, letter, 3);
    } else {
        let joint = text[start - 1];
        assert(text.subrange(2, name.len() as int + 2) =~= name);
        lemma_long_one(table, text, flag, name, joint);
    }
}

/// CL-3, whole.
pub(super) proof fn lemma_letters(table: TableModel, a: u8, b: u8, one: int, two: int)
    requires
        table.flags.len() <= usize::MAX,
        spec_needing_nothing(table) == table,
        spec_find_short(table.flags, a, 0) == Some(one),
        spec_find_short(table.flags, b, 0) == Some(two),
        table.flags[one].takes is Nothing,
        table.flags[two].takes is Nothing,
    ensures
        spec_read(table, seq![b'-', a, b], 0, spec_none()) == spec_got(
            seq![spec_bare(one as usize), spec_bare(two as usize)],
            Seq::empty(),
            None,
        ),
        spec_read(table, seq![b'-', a, b' ', b'-', b], 0, spec_none()) == spec_got(
            seq![spec_bare(one as usize), spec_bare(two as usize)],
            Seq::empty(),
            None,
        ),
{
    let flags = seq![spec_bare(one as usize), spec_bare(two as usize)];
    let reading = ReadingModel { flags, args: Seq::empty(), rest: None };
    let start = spec_reader(0);
    let first = spec_with_bare(start, one, 2);

    let text = seq![b'-', a, b];
    let last = spec_with_bare(first, two, 3);
    assert(last.flags =~= flags);
    assert(spec_short_flags(table, text, spec_none(), last, 3) == WordStep::Next(last));
    assert(spec_short_flags(table, text, spec_none(), first, 2) == WordStep::Next(last));
    assert(spec_read_on(table, text, spec_none(), last) == Ok::<ReadingModel, Mistake>(reading));

    let text = seq![b'-', a, b' ', b'-', b];
    let last = spec_with_bare(first, two, 5);
    assert(spec_short_flags(table, text, spec_none(), first, 2) == WordStep::Next(first));
    assert(spec_short_flags(table, text, spec_none(), last, 5) == WordStep::Next(last));
    assert(spec_read_on(table, text, spec_none(), last) == Ok::<ReadingModel, Mistake>(reading));
    assert(spec_read_on(table, text, spec_none(), first) == Ok::<ReadingModel, Mistake>(reading));
}

/// CL-5 and CL-12. What was escaped closes at its end, and is itself again.
pub(super) proof fn lemma_escaped(text: Seq<u8>, at: int, bytes: Seq<u8>, mark: u8)
    requires
        mark == b'"' || mark == b'\'',
        0 <= at < text.len(),
        text.subrange(at, text.len() - 1) == spec_escaped(bytes, mark),
        text[text.len() - 1] == mark,
    ensures
        spec_close(text, spec_none(), mark, at) == Some(text.len() - 1),
        spec_unescaped(text, spec_none(), mark, at, text.len() - 1) == bytes,
    decreases bytes.len(),
{
    let end = text.len() - 1;
    let escaped = spec_escaped(bytes, mark);
    let part = text.subrange(at, end);
    if bytes.len() > 0 {
        let less = bytes.drop_first();
        let rest = spec_escaped(less, mark);
        if bytes[0] == mark || bytes[0] == b'\\' {
            assert(part[0] == escaped[0] && part[1] == escaped[1]);
            assert(text.subrange(at + 2, end) =~= part.skip(2));
            assert(escaped.skip(2) =~= rest);
            lemma_escaped(text, at + 2, less, mark);
        } else {
            assert(part[0] == escaped[0]);
            assert(text.subrange(at + 1, end) =~= part.skip(1));
            assert(escaped.skip(1) =~= rest);
            lemma_escaped(text, at + 1, less, mark);
        }
    } else {
        assert(bytes =~= Seq::empty());
    }
}

/// CL-12, whole.
pub(super) proof fn lemma_any_text(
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
            &&& spec_read(table, text, 0, spec_none()) == spec_got(
                seq![spec_valued(flag as usize, start as usize, text.len() as usize)],
                Seq::empty(),
                None,
            )
            &&& spec_unquote(text, spec_none(), start, text.len() as int) == bytes
        }),
{
    let text = seq![b'-', b'-'] + name + seq![joint] + spec_in_marks(bytes, mark);
    let start = name.len() as int + 3;
    let marks = spec_in_marks(bytes, mark);
    assert(text.subrange(start + 1, text.len() - 1) =~= spec_escaped(bytes, mark));
    lemma_escaped(text, start + 1, bytes, mark);
    assert(text.subrange(2, name.len() as int + 2) =~= name);
    lemma_long_one(table, text, flag, name, joint);
}

} // verus!
