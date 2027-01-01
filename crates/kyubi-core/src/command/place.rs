// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What stands at the caret, and which flags are offered there (CL-13).
use vstd::prelude::*;

#[cfg(verus_only)]
use super::reader::*;
#[cfg(verus_only)]
use super::words::*;
#[cfg(verus_only)]
use super::*;

verus! {

/// CL-13. The flags offered: which, and that they rise.
pub(super) proof fn lemma_open(flags: Seq<FlagModel>, given: Seq<Given>, upto: int)
    requires
        0 <= upto <= flags.len() <= usize::MAX,
    ensures
        ({
            let open = spec_open(flags, given, upto);
            &&& forall|i: int| 0 <= i < open.len() ==> (#[trigger] open[i]) < upto
            &&& forall|i: int, j: int|
                0 <= i < j < open.len() ==> (#[trigger] open[i]) < (#[trigger] open[j])
            &&& forall|flag: usize| #[trigger]
                open.contains(flag) <==> flag < upto && (flags[flag as int].takes is Many
                    || !spec_was_given(given, flag as int)) && spec_can_be_typed(flags[flag as int])
        }),
    decreases upto,
{
    if upto > 0 {
        lemma_open(flags, given, upto - 1);
        let less = spec_open(flags, given, upto - 1);
        let open = spec_open(flags, given, upto);
        let last = (upto - 1) as usize;
        if open != less {
            assert(open[less.len() as int] == last);
            assert forall|flag: usize| #[trigger]
                open.contains(flag) <==> less.contains(flag) || flag == last by {
                if less.contains(flag) {
                    let i = choose|i: int| 0 <= i < less.len() && less[i] == flag;
                    assert(open[i] == flag);
                }
                if open.contains(flag) && flag != last {
                    let i = choose|i: int| 0 <= i < open.len() && open[i] == flag;
                }
            }
        }
    }
}

/// CL-13. What a spot says, where the text ends at the caret.
pub(super) open spec fn spec_spot_ok(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    spot: SpotModel,
) -> bool {
    &&& match spot.place {
        Place::Nothing => true,
        Place::Flag { start } => from <= start < text.len() && text[start as int] == b'-',
        Place::Argument { start } => from <= start < text.len() && (spec_is_argument(
            table.arguments,
            text[start as int],
        ) || table.arguments is People && text[start as int] == b'*' && start + 1 == text.len()),
        Place::Value { flag, start } => from < start <= text.len() && flag < table.flags.len() && !(
        table.flags[flag as int].takes is Nothing),
        Place::Between { argument } => argument ==> !(table.arguments is None),
        Place::Rest { start } => from <= start < text.len() && !(table.follows is Nothing),
    }
    &&& spot.open.len() > 0 ==> spot.place is Flag || spot.place is Between
    &&& forall|i: int| 0 <= i < spot.open.len() ==> (#[trigger] spot.open[i]) < table.flags.len()
    &&& forall|i: int, j: int|
        0 <= i < j < spot.open.len() ==> (#[trigger] spot.open[i]) < (#[trigger] spot.open[j])
}

pub(super) proof fn lemma_spot(
    table: TableModel,
    text: Seq<u8>,
    from: int,
    mentions: Seq<Mention>,
    reader: Reader,
)
    requires
        text.len() <= usize::MAX,
        table.flags.len() <= usize::MAX,
        spec_apart(mentions),
        mentions.len() <= usize::MAX,
        spec_reader_ok(text, from, mentions, reader),
        spec_flags_ok(table, text, from, mentions, reader.flags, reader.at),
    ensures
        spec_spot_ok(table, text, from, spec_spot_on(table, text, mentions, reader)),
    decreases text.len() - reader.at,
{
    let at = spec_word_start(text, mentions, reader.at);
    lemma_next_start(text, from, mentions, reader);
    lemma_open(table.flags, reader.flags, table.flags.len() as int);
    if at < text.len() {
        lemma_sound_word(table, text, from, mentions, reader, at);
        if let WordStep::Next(next) = spec_word(table, text, mentions, reader, at) {
            lemma_word_next(table, text, mentions, reader, at);
            if next.at < text.len() {
                lemma_spot(table, text, from, mentions, next);
            }
        }
    }
}

pub(super) proof fn lemma_place(table: TableModel, text: Seq<u8>, from: int, mentions: Seq<Mention>)
    requires
        0 <= from <= text.len() <= usize::MAX,
        table.flags.len() <= usize::MAX,
        spec_apart(mentions),
        mentions.len() <= usize::MAX,
    ensures
        spec_spot_ok(table, text, from, spec_spot_on(table, text, mentions, spec_reader(from))),
{
    lemma_spot(table, text, from, mentions, spec_reader(from));
}

} // verus!
