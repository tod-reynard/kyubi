// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the recursive specification functions of [`crate::command`] over one
//! word say in quantifiers. Every other proof about a command starts from
//! these.
use vstd::prelude::*;

#[cfg(verus_only)]
use super::*;

verus! {

/// [`spec_covered`] with a quantifier.
pub(super) proof fn lemma_covered(mentions: Seq<Mention>, at: int)
    ensures
        spec_covered(mentions, at) <==> exists|i: int|
            0 <= i < mentions.len() && (#[trigger] mentions[i]).start <= at < mentions[i].end,
    decreases mentions.len(),
{
    if mentions.len() > 0 {
        let less = mentions.drop_last();
        lemma_covered(less, at);
        assert forall|i: int|
            0 <= i < mentions.len() && (#[trigger] mentions[i]).start <= at
                < mentions[i].end implies spec_covered(mentions, at) by {
            if i < less.len() {
                assert(less[i] == mentions[i]);
            }
        }
        if spec_covered(mentions, at) {
            let last = mentions.len() - 1;
            if !(mentions[last].start <= at < mentions[last].end) {
                let i = choose|i: int|
                    0 <= i < less.len() && (#[trigger] less[i]).start <= at < less[i].end;
            }
        }
    }
}

/// Whether a mention holds a byte is told by the first that does not end
/// before it.
pub(super) proof fn lemma_held(mentions: Seq<Mention>, place: int, at: int)
    requires
        spec_apart(mentions),
        spec_passed(mentions, place, at),
        place < mentions.len() ==> mentions[place].end > at,
    ensures
        spec_covered(mentions, at) <==> place < mentions.len() && mentions[place].start <= at,
{
    lemma_covered(mentions, at);
    if spec_covered(mentions, at) {
        let i = choose|i: int|
            0 <= i < mentions.len() && (#[trigger] mentions[i]).start <= at < mentions[i].end;
    }
}

/// What a span holds is told by the first mention that does not end before
/// it.
pub(super) proof fn lemma_holds(mentions: Seq<Mention>, place: int, start: int, end: int, upto: int)
    requires
        spec_apart(mentions),
        spec_passed(mentions, place, start),
        place < mentions.len() ==> mentions[place].end > start,
        start <= end,
        0 <= upto <= mentions.len(),
    ensures
        spec_holds(mentions, start, end, upto) == if place < upto && mentions[place].start < end {
            if mentions[place].start == start && mentions[place].end == end {
                Holds::Mention(place as usize)
            } else {
                Holds::Mixed
            }
        } else {
            Holds::Text
        },
    decreases upto,
{
    if upto > 0 {
        lemma_holds(mentions, place, start, end, upto - 1);
        let last = mentions[upto - 1];
    }
}

/// [`spec_holds`] with quantifiers, for any list.
pub(super) proof fn lemma_holds_plain(mentions: Seq<Mention>, start: int, end: int, upto: int)
    requires
        0 <= upto <= mentions.len() <= usize::MAX,
        forall|i: int| 0 <= i < mentions.len() ==> (#[trigger] mentions[i]).start < mentions[i].end,
    ensures
        spec_holds(mentions, start, end, upto) is Text <==> forall|i: int|
            0 <= i < upto ==> (#[trigger] mentions[i]).end <= start || end <= mentions[i].start,
        spec_holds(mentions, start, end, upto) matches Holds::Mention(i) ==> i < upto
            && mentions[i as int].start == start && mentions[i as int].end == end,
    decreases upto,
{
    if upto > 0 {
        lemma_holds_plain(mentions, start, end, upto - 1);
        let last = mentions[upto - 1];
    }
}

/// A span with no byte of a mention in it holds text.
pub(super) proof fn lemma_span_text(mentions: Seq<Mention>, start: int, end: int)
    requires
        spec_apart(mentions),
        mentions.len() <= usize::MAX,
        0 <= start < end,
        forall|i: int| start <= i < end ==> !#[trigger] spec_covered(mentions, i),
    ensures
        spec_span(mentions, start, end).holds is Text,
{
    lemma_holds_plain(mentions, start, end, mentions.len() as int);
    assert forall|i: int| 0 <= i < mentions.len() implies (#[trigger] mentions[i]).end <= start
        || end <= mentions[i].start by {
        let at = if mentions[i].start < start {
            start
        } else {
            mentions[i].start as int
        };
        lemma_covered(mentions, at);
    }
}

/// A span of text has no byte of a mention in it.
pub(super) proof fn lemma_text_uncovered(mentions: Seq<Mention>, start: int, end: int, at: int)
    requires
        spec_apart(mentions),
        mentions.len() <= usize::MAX,
        0 <= start <= at < end,
        spec_span(mentions, start, end).holds is Text,
    ensures
        !spec_covered(mentions, at),
{
    lemma_holds_plain(mentions, start, end, mentions.len() as int);
    lemma_covered(mentions, at);
}

/// What [`spec_fits`] says is SL-6's.
pub(super) proof fn lemma_fits(len: int, mentions: Seq<Mention>)
    ensures
        spec_fits(len, mentions) == crate::composer::spec_mentions_ok(len, mentions),
        spec_fits(len, mentions) ==> spec_apart(mentions),
{
    crate::composer::lemma_sl6_an_edit_leaves_a_mention_list(
        len,
        mentions,
        crate::composer::DraftEdit { start: 0, end: 0, inserted: 0, mention: false },
    );
}

/// Each mention of a list ends behind as many bytes as there are mentions up
/// to it.
pub(super) proof fn lemma_behind(mentions: Seq<Mention>, i: int)
    requires
        spec_apart(mentions),
        0 <= i < mentions.len(),
    ensures
        mentions[i].end >= i + 1,
    decreases i,
{
    if i > 0 {
        lemma_behind(mentions, i - 1);
    }
}

/// A draft has no more mentions than bytes.
pub(super) proof fn lemma_fits_apart(len: int, mentions: Seq<Mention>)
    requires
        spec_fits(len, mentions),
    ensures
        spec_apart(mentions),
        mentions.len() == 0 || mentions.len() <= len,
{
    if mentions.len() > 0 {
        lemma_behind(mentions, mentions.len() - 1);
    }
}

/// Where a word starts.
pub(super) proof fn lemma_word_start(text: Seq<u8>, mentions: Seq<Mention>, at: int)
    requires
        0 <= at <= text.len(),
    ensures
        ({
            let start = spec_word_start(text, mentions, at);
            &&& at <= start <= text.len()
            &&& forall|i: int| at <= i < start ==> #[trigger] spec_break(text, mentions, i)
            &&& start < text.len() ==> !spec_break(text, mentions, start)
        }),
    decreases text.len() - at,
{
    if at < text.len() && spec_break(text, mentions, at) {
        lemma_word_start(text, mentions, at + 1);
    }
}

/// The one place where a word starts.
pub(super) proof fn lemma_word_start_is(text: Seq<u8>, mentions: Seq<Mention>, at: int, start: int)
    requires
        0 <= at <= start <= text.len(),
        forall|i: int| at <= i < start ==> #[trigger] spec_break(text, mentions, i),
        start < text.len() ==> !spec_break(text, mentions, start),
    ensures
        spec_word_start(text, mentions, at) == start,
{
    lemma_word_start(text, mentions, at);
    let other = spec_word_start(text, mentions, at);
}

/// Where a word ends.
pub(super) proof fn lemma_word_end(text: Seq<u8>, mentions: Seq<Mention>, at: int)
    requires
        0 <= at <= text.len(),
    ensures
        ({
            let end = spec_word_end(text, mentions, at);
            &&& at <= end <= text.len()
            &&& forall|i: int| at <= i < end ==> !#[trigger] spec_break(text, mentions, i)
            &&& end < text.len() ==> spec_break(text, mentions, end)
        }),
    decreases text.len() - at,
{
    if at < text.len() && !spec_break(text, mentions, at) {
        lemma_word_end(text, mentions, at + 1);
    }
}

/// The one place where a word ends.
pub(super) proof fn lemma_word_end_is(text: Seq<u8>, mentions: Seq<Mention>, at: int, end: int)
    requires
        0 <= at <= end <= text.len(),
        forall|i: int| at <= i < end ==> !#[trigger] spec_break(text, mentions, i),
        end < text.len() ==> spec_break(text, mentions, end),
    ensures
        spec_word_end(text, mentions, at) == end,
{
    lemma_word_end(text, mentions, at);
    let other = spec_word_end(text, mentions, at);
}

/// Where a long flag's name ends.
pub(super) proof fn lemma_name_end(text: Seq<u8>, mentions: Seq<Mention>, at: int)
    requires
        0 <= at <= text.len(),
    ensures
        ({
            let end = spec_name_end(text, mentions, at);
            &&& at <= end <= text.len()
            &&& forall|i: int|
                at <= i < end ==> !spec_break(text, mentions, i) && ((#[trigger] text[i]) != b'='
                    || spec_covered(mentions, i))
            &&& end < text.len() ==> spec_break(text, mentions, end) || text[end] == b'='
                && !spec_covered(mentions, end)
        }),
    decreases text.len() - at,
{
    if at < text.len() && !spec_break(text, mentions, at) && (text[at] != b'=' || spec_covered(
        mentions,
        at,
    )) {
        lemma_name_end(text, mentions, at + 1);
    }
}

/// The one place where a long flag's name ends.
pub(super) proof fn lemma_name_end_is(text: Seq<u8>, mentions: Seq<Mention>, at: int, end: int)
    requires
        0 <= at <= end <= text.len(),
        forall|i: int|
            at <= i < end ==> !spec_break(text, mentions, i) && ((#[trigger] text[i]) != b'='
                || spec_covered(mentions, i)),
        end < text.len() ==> spec_break(text, mentions, end) || text[end] == b'=' && !spec_covered(
            mentions,
            end,
        ),
    ensures
        spec_name_end(text, mentions, at) == end,
{
    lemma_name_end(text, mentions, at);
    let other = spec_name_end(text, mentions, at);
}

/// Which word is `--`.
pub(super) proof fn lemma_two_dashes(text: Seq<u8>, mentions: Seq<Mention>, at: int)
    requires
        0 <= at < text.len(),
    ensures
        spec_ends_flags(text, mentions, at) <==> {
            &&& spec_flag_word(text, mentions, at)
            &&& text[at + 1] == b'-' && !spec_covered(mentions, at + 1)
            &&& at + 2 >= text.len() || spec_break(text, mentions, at + 2)
        },
{
    if spec_flag_word(text, mentions, at) && text[at + 1] == b'-' {
        lemma_word_end(text, mentions, at + 2);
        assert(spec_word_end(text, mentions, at + 1) == spec_word_end(text, mentions, at + 2));
    }
}

/// Where a character ends.
pub(super) proof fn lemma_char_end(text: Seq<u8>, at: int)
    requires
        0 <= at <= text.len(),
    ensures
        at <= spec_char_end(text, at) <= text.len(),
        spec_boundary(text, spec_char_end(text, at)),
    decreases text.len() - at,
{
    if at < text.len() && 0x80u8 <= text[at] < 0xc0u8 {
        lemma_char_end(text, at + 1);
    }
}

/// [`spec_hidden_flag`] with quantifiers.
pub(super) proof fn lemma_hidden_flag(text: Seq<u8>, mentions: Seq<Mention>, at: int, end: int)
    ensures
        match spec_hidden_flag(text, mentions, at, end) {
            Some(flag) => at <= flag < end && spec_behind_wide(text, flag) && spec_looks(
                text,
                mentions,
                flag,
            ) && forall|i: int|
                at <= i < flag ==> !(spec_behind_wide(text, i) && #[trigger] spec_looks(
                    text,
                    mentions,
                    i,
                )),
            None => forall|i: int|
                at <= i < end ==> !(spec_behind_wide(text, i) && #[trigger] spec_looks(
                    text,
                    mentions,
                    i,
                )),
        },
    decreases end - at,
{
    if at < end && !(spec_behind_wide(text, at) && spec_looks(text, mentions, at)) {
        lemma_hidden_flag(text, mentions, at + 1, end);
    }
}

/// Where a quotation closes, and what stands before that.
pub(super) proof fn lemma_close(text: Seq<u8>, mentions: Seq<Mention>, mark: u8, at: int)
    requires
        0 <= at,
    ensures
        match spec_close(text, mentions, mark, at) {
            Some(close) => at <= close < text.len() && text[close] == mark && !spec_covered(
                mentions,
                close,
            ),
            None => forall|i: int|
                at <= i < text.len() && (#[trigger] text[i]) == mark && !spec_covered(mentions, i)
                    ==> at < i && text[i - 1] == b'\\',
        },
    decreases text.len() - at,
{
    if at < text.len() && !(text[at] == mark && !spec_covered(mentions, at)) {
        if spec_escapes(text, mentions, mark, at, text.len() as int) {
            lemma_close(text, mentions, mark, at + 2);
        } else {
            lemma_close(text, mentions, mark, at + 1);
        }
    }
}

/// Where a value ends, whatever it is.
pub(super) proof fn lemma_value(text: Seq<u8>, mentions: Seq<Mention>, at: int)
    requires
        0 <= at <= text.len(),
    ensures
        match spec_value(text, mentions, at) {
            ValueEnd::At(end) => {
                &&& at <= end <= text.len()
                &&& end == text.len() || spec_break(text, mentions, end)
                &&& at < text.len() && !spec_break(text, mentions, at) ==> at < end
            },
            ValueEnd::Unclosed => spec_quoted(text, mentions, at),
            ValueEnd::Behind(behind) => {
                &&& at + 1 < behind < text.len()
                &&& !spec_break(text, mentions, behind)
                &&& text[behind - 1] == b'"' || text[behind - 1] == b'\''
                &&& spec_quoted(text, mentions, at)
            },
            ValueEnd::Flag(flag) => {
                &&& at <= flag < spec_word_end(text, mentions, at)
                &&& spec_behind_wide(text, flag) && spec_looks(text, mentions, flag)
                &&& !spec_quoted(text, mentions, at)
            },
        },
{
    lemma_plain_value(text, mentions, at);
    if spec_quoted(text, mentions, at) {
        lemma_close(text, mentions, text[at], at + 1);
    }
}

/// Where a value without a quotation ends.
pub(super) proof fn lemma_plain_value(text: Seq<u8>, mentions: Seq<Mention>, at: int)
    requires
        0 <= at <= text.len(),
    ensures
        match spec_plain_value(text, mentions, at) {
            ValueEnd::At(end) => {
                &&& at <= end <= text.len()
                &&& end == spec_word_end(text, mentions, at)
                &&& end == text.len() || spec_break(text, mentions, end)
                &&& at < text.len() && !spec_break(text, mentions, at) ==> at < end
                &&& forall|i: int|
                    at <= i < end ==> !(spec_behind_wide(text, i) && #[trigger] spec_looks(
                        text,
                        mentions,
                        i,
                    ))
            },
            ValueEnd::Flag(flag) => {
                &&& at <= flag < spec_word_end(text, mentions, at)
                &&& spec_behind_wide(text, flag) && spec_looks(text, mentions, flag)
            },
            _ => false,
        },
{
    lemma_hidden_flag(text, mentions, at, spec_word_end(text, mentions, at));
    if at < text.len() && !spec_break(text, mentions, at) {
        lemma_word_end(text, mentions, at + 1);
    }
}

/// [`spec_was_given`] with a quantifier.
pub(super) proof fn lemma_was_given(given: Seq<Given>, flag: int)
    ensures
        spec_was_given(given, flag) <==> exists|i: int|
            0 <= i < given.len() && (#[trigger] given[i]).flag == flag,
    decreases given.len(),
{
    if given.len() > 0 {
        let less = given.drop_last();
        lemma_was_given(less, flag);
        assert forall|i: int|
            0 <= i < given.len() && (#[trigger] given[i]).flag == flag implies spec_was_given(
            given,
            flag,
        ) by {
            if i < less.len() {
                assert(less[i] == given[i]);
            }
        }
        if spec_was_given(given, flag) && given[given.len() - 1].flag != flag {
            let i = choose|i: int| 0 <= i < less.len() && (#[trigger] less[i]).flag == flag;
        }
    }
}

/// The first flag with a letter.
pub(super) proof fn lemma_find_short(flags: Seq<FlagModel>, letter: u8, from: int)
    requires
        0 <= from,
    ensures
        match spec_find_short(flags, letter, from) {
            Some(flag) => from <= flag < flags.len() && spec_letter(letter) && flags[flag].short
                == Some(letter),
            None => !spec_letter(letter) || forall|i: int|
                from <= i < flags.len() ==> (#[trigger] flags[i]).short != Some(letter),
        },
    decreases flags.len() - from,
{
    if from < flags.len() && spec_letter(letter) && flags[from].short != Some(letter) {
        lemma_find_short(flags, letter, from + 1);
    }
}

/// The first flag with a name.
pub(super) proof fn lemma_named(flags: Seq<FlagModel>, name: Seq<u8>, from: int)
    requires
        0 <= from,
    ensures
        match spec_named(flags, name, from) {
            Some(flag) => from <= flag < flags.len() && flags[flag].long == name && spec_typable(
                name,
            ) && forall|i: int| from <= i < flag ==> (#[trigger] flags[i]).long != name,
            None => !spec_typable(name) || forall|i: int|
                from <= i < flags.len() ==> (#[trigger] flags[i]).long != name,
        },
    decreases flags.len() - from,
{
    if from < flags.len() && !(flags[from].long == name && spec_typable(name)) {
        lemma_named(flags, name, from + 1);
    }
}

/// The first flag whose name begins so.
pub(super) proof fn lemma_begun(flags: Seq<FlagModel>, name: Seq<u8>, from: int)
    requires
        0 <= from,
    ensures
        match spec_begun(flags, name, from) {
            Some(flag) => from <= flag < flags.len() && spec_begins(flags[flag], name) && forall|
                i: int,
            |
                from <= i < flag ==> !spec_begins(#[trigger] flags[i], name),
            None => forall|i: int|
                from <= i < flags.len() ==> !spec_begins(#[trigger] flags[i], name),
        },
    decreases flags.len() - from,
{
    if from < flags.len() && !spec_begins(flags[from], name) {
        lemma_begun(flags, name, from + 1);
    }
}

/// What a long name finds is a flag of the table, or nothing.
pub(super) proof fn lemma_find_long(flags: Seq<FlagModel>, name: Seq<u8>)
    ensures
        match spec_find_long(flags, name) {
            Found::Flag(flag) => 0 <= flag < flags.len() && name.len() > 0 && spec_begins(
                flags[flag],
                name,
            ),
            Found::Unknown => name.len() == 0 || forall|i: int|
                0 <= i < flags.len() ==> !spec_begins(#[trigger] flags[i], name),
            Found::Ambiguous => exists|i: int, j: int|
                0 <= i < j < flags.len() && spec_begins(#[trigger] flags[i], name) && spec_begins(
                    #[trigger] flags[j],
                    name,
                ),
        },
{
    lemma_named(flags, name, 0);
    lemma_begun(flags, name, 0);
    assert(name.subrange(0, name.len() as int) =~= name);
    if let Some(first) = spec_begun(flags, name, 0) {
        lemma_begun(flags, name, first + 1);
    }
}

/// [`spec_typable`] with a quantifier.
pub(super) proof fn lemma_typable(long: Seq<u8>, at: int)
    requires
        0 <= at,
    ensures
        spec_typable_from(long, at) <==> forall|i: int|
            at <= i < long.len() ==> (#[trigger] long[i]) != b'=' && !spec_space(long[i]),
    decreases long.len() - at,
{
    if at < long.len() {
        lemma_typable(long, at + 1);
    }
}

/// [`spec_begins`] letter by letter.
pub(super) proof fn lemma_letters_begin(flags: Seq<FlagModel>, name: Seq<u8>, i: int)
    ensures
        spec_letters_begin(flags, name, i) <==> 0 <= i < flags.len() && spec_begins(flags[i], name),
{
    if 0 <= i < flags.len() && name.len() <= flags[i].long.len() {
        let long = flags[i].long;
        lemma_typable(long, 0);
        if spec_letters_begin(flags, name, i) {
            assert(long.subrange(0, name.len() as int) =~= name);
        }
    }
}

} // verus!
