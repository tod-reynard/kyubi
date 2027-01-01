// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The commands bots describe in a room (D920, MSC4391): which are offered,
//! which one a name means, and which parameter each word behind it is for.
//!
//! Component 160 of [verification.md](../../../docs/verification.md),
//! properties BO-1 to BO-15. A bot command's optional parameters are flags,
//! which [`read`](crate::command::read) takes first; the rest of the draft, its
//! `rest`, is this module's. The shell asks:
//!
//! - [`name_typable`] for whether a command's name can be typed, and its bot's
//!   localpart behind an `@`, and [`key_typable`] for whether a key can;
//! - [`kept`] once for each description: whether the command may be shown,
//!   and which of its parameters Kyubi knows how to fill;
//! - [`takes`] and [`fill`] for what an optional and a required parameter take;
//! - [`offered`] when a room's descriptions or members change;
//! - [`resolve`] for the command `/name`, `/name@localpart` or
//!   `/name@localpart:server` means, and [`written`] for the shortest of these
//!   that means a command of the menu;
//! - [`value_words`] and [`share`] for the values of the required parameters,
//!   and [`parameter_at`] for those that a word may belong to;
//! - [`fit`] for the variant of a parameter's type a word is, and
//!   [`whole_number`] and [`truth`] for whether it is an integer or a boolean.
//!
//! A bot's strings are a stranger's. But for a name and a key as they are typed
//! they stay in the shell, which gives each bot, localpart, name and key a
//! number of its own: it hands the numbers out one by one and never hashes, or
//! two bots could have one number. The draft is the user's. Nothing here is
//! written to a log.
#![expect(
    clippy::manual_range_contains,
    reason = "the comparisons are the spec functions' ranges, written as they write them"
)]
use vstd::prelude::*;

#[cfg(verus_only)]
use crate::command::{
    Holds, lemma_close, lemma_covered, lemma_escaped, lemma_fits, lemma_word_end,
    lemma_word_end_is, lemma_word_start, lemma_word_start_is, spec_apart, spec_behind_wide,
    spec_boundary, spec_break, spec_close, spec_escaped, spec_fits, spec_in_marks, spec_passed,
    spec_plain, spec_quoted, spec_space, spec_span, spec_typable, spec_typable_from, spec_unquote,
    spec_wide, spec_word_end, spec_word_start,
};
use crate::command::{Span, Takes, close, parts, quoted, space, span, wide, word_end, word_start};
use crate::composer::{Mention, mentions_ok};

verus! {

/// BO-1. Where the word that starts at `start` ends.
pub closed spec fn spec_word_reach(text: Seq<u8>, mentions: Seq<Mention>, start: int) -> WordReach {
    if !spec_quoted(text, mentions, start) {
        WordReach::At(spec_word_end(text, mentions, start))
    } else {
        match spec_close(text, mentions, text[start], start + 1) {
            None => WordReach::Unclosed,
            Some(mark) => if mark + 1 < text.len() && !spec_break(text, mentions, mark + 1) {
                WordReach::Behind(mark + 1)
            } else {
                WordReach::At(mark + 1)
            },
        }
    }
}

/// BO-1 and BO-2. The words from `at` on, behind those of `words`.
pub closed spec fn spec_words_on(
    text: Seq<u8>,
    mentions: Seq<Mention>,
    at: int,
    words: Seq<Span>,
) -> Result<Seq<Span>, BrokenWords>
    decreases text.len() - at,
{
    let start = spec_word_start(text, mentions, at);
    if !(at <= start < text.len()) {
        Ok(words)
    } else {
        match spec_word_reach(text, mentions, start) {
            WordReach::At(end) => if start < end <= text.len() {
                spec_words_on(text, mentions, end, words.push(spec_span(mentions, start, end)))
            } else {
                Ok(words)
            },
            WordReach::Unclosed => Err(
                BrokenWords::Unclosed { before: words.len() as usize, start: start as usize },
            ),
            WordReach::Behind(behind) => Err(
                BrokenWords::Behind {
                    before: words.len() as usize,
                    start: start as usize,
                    at: behind as usize,
                },
            ),
        }
    }
}

/// BO-1 and BO-2. The words of the draft from `from` on.
pub closed spec fn spec_value_words(text: Seq<u8>, mentions: Seq<Mention>, from: int) -> Result<
    Seq<Span>,
    BrokenWords,
> {
    if from > text.len() || !spec_fits(text.len() as int, mentions) {
        Err(BrokenWords::Malformed)
    } else {
        spec_words_on(text, mentions, from, Seq::empty())
    }
}

/// BO-1, in literal terms: the byte at `at` is a space, a tab, a line feed or a
/// carriage return, and no mention holds it.
pub open spec fn spec_gap(text: Seq<u8>, mentions: Seq<Mention>, at: int) -> bool {
    &&& text[at] == 0x20u8 || text[at] == 0x09u8 || text[at] == 0x0au8 || text[at] == 0x0du8
    &&& forall|m: int|
        0 <= m < mentions.len() ==> !((#[trigger] mentions[m]).start <= at < mentions[m].end)
}

/// BO-1, in literal terms: `at` is in one of the words.
pub open spec fn spec_in_a_word(words: Seq<Span>, at: int) -> bool {
    exists|i: int| 0 <= i < words.len() && (#[trigger] words[i]).start <= at < words[i].end
}

/// BO-1, in literal terms: the first byte is a quotation mark that no mention
/// holds, and the last byte is the same mark.
pub open spec fn spec_marked(text: Seq<u8>, mentions: Seq<Mention>, word: Span) -> bool {
    &&& text[word.start as int] == b'"' || text[word.start as int] == b'\''
    &&& forall|m: int|
        0 <= m < mentions.len() ==> !((#[trigger] mentions[m]).start <= word.start
            < mentions[m].end)
    &&& word.end - word.start >= 2
    &&& text[word.end - 1] == text[word.start as int]
}

/// BO-1, in literal terms: the words stand in order with white space between
/// them, everything outside them is white space, and white space in one of them
/// stands in a quotation.
pub open spec fn spec_parted(
    text: Seq<u8>,
    mentions: Seq<Mention>,
    from: int,
    words: Seq<Span>,
) -> bool {
    &&& forall|i: int|
        0 <= i < words.len() ==> from <= (#[trigger] words[i]).start < words[i].end <= text.len()
    &&& forall|i: int, j: int|
        0 <= i < j < words.len() ==> (#[trigger] words[i]).end < (#[trigger] words[j]).start
    &&& forall|at: int|
        from <= at < text.len() && !(#[trigger] spec_in_a_word(words, at)) ==> spec_gap(
            text,
            mentions,
            at,
        )
    &&& forall|i: int, at: int|
        0 <= i < words.len() && (#[trigger] words[i]).start <= at < words[i].end
            && #[trigger] spec_gap(text, mentions, at) ==> spec_marked(text, mentions, words[i])
}

/// BO-3. The first parameter from `at` on that takes any number of words.
pub closed spec fn spec_first_many(parameters: Seq<Fill>, at: int) -> Option<int>
    decreases parameters.len() - at,
{
    if !(0 <= at < parameters.len()) {
        None
    } else if parameters[at] is Many {
        Some(at)
    } else {
        spec_first_many(parameters, at + 1)
    }
}

/// BO-3. The parameter that takes the words left over when each has one.
pub closed spec fn spec_taker(parameters: Seq<Fill>) -> Option<int> {
    match spec_first_many(parameters, 0) {
        Some(many) => Some(many),
        None => if parameters.len() > 0 && parameters.last() is Text {
            Some(parameters.len() - 1)
        } else {
            None
        },
    }
}

/// BO-3. The words of the parameter `at`, where `taker` takes `over` words
/// beside its own.
pub closed spec fn spec_part(taker: int, over: int, at: int) -> Share {
    Share {
        from: (if at <= taker {
            at
        } else {
            at + over
        }) as usize,
        to: (if at < taker {
            at + 1
        } else {
            at + over + 1
        }) as usize,
    }
}

/// BO-3 and BO-4. Which words each parameter gets, or why they do not go
/// round.
pub closed spec fn spec_share(words: int, parameters: Seq<Fill>) -> Result<Seq<Share>, Misfit> {
    let over = words - parameters.len();
    if over < 0 {
        Err(Misfit::Missing { parameter: words as usize })
    } else if over == 0 {
        Ok(Seq::new(parameters.len(), |at: int| spec_part(parameters.len() as int, 0, at)))
    } else {
        match spec_taker(parameters) {
            Some(taker) => Ok(Seq::new(parameters.len(), |at: int| spec_part(taker, over, at))),
            None => Err(Misfit::TooMany { word: parameters.len() as usize }),
        }
    }
}

/// BO-3, in literal terms: whether `at` is the one parameter that may get more
/// than one word.
pub open spec fn spec_may_take_more(parameters: Seq<Fill>, at: int) -> bool {
    ||| parameters[at] is Many && forall|i: int| 0 <= i < at ==> !(#[trigger] parameters[i] is Many)
    ||| parameters[at] is Text && at == parameters.len() - 1 && forall|i: int|
        0 <= i < parameters.len() ==> !(#[trigger] parameters[i] is Many)
}

/// BO-3, in literal terms: the parameters get all words, in order, each at
/// least one, and only one of them more.
pub open spec fn spec_dealt(words: int, parameters: Seq<Fill>, shares: Seq<Share>) -> bool {
    &&& shares.len() == parameters.len()
    &&& shares.len() == 0 ==> words == 0
    &&& shares.len() > 0 ==> shares[0].from == 0 && shares.last().to == words
    &&& forall|i: int, j: int|
        #![trigger shares[i], shares[j]]
        0 <= i && j == i + 1 && j < shares.len() ==> shares[i].to == shares[j].from
    &&& forall|i: int| 0 <= i < shares.len() ==> (#[trigger] shares[i]).from < shares[i].to
    &&& forall|i: int|
        0 <= i < shares.len() && (#[trigger] shares[i]).to - shares[i].from > 1
            ==> spec_may_take_more(parameters, i)
}

/// BO-5. The parameter that the word `word` of `words` is for, as things stand.
pub closed spec fn spec_parameter_at(word: int, words: int, parameters: Seq<Fill>) -> Option<int> {
    let over = words - parameters.len();
    if !(0 <= word < words) {
        None
    } else if over <= 0 {
        Some(word)
    } else {
        match spec_taker(parameters) {
            Some(taker) => if word < taker {
                Some(word)
            } else if word <= taker + over {
                Some(taker)
            } else {
                Some(word - over)
            },
            None => if word < parameters.len() {
                Some(word)
            } else {
                None
            },
        }
    }
}

/// BO-5. The parameters that the word may be for: as things stand, and at the
/// earliest once more words are typed behind it.
pub closed spec fn spec_reach(word: int, words: int, parameters: Seq<Fill>) -> Option<Reach> {
    match spec_parameter_at(word, words, parameters) {
        None => None,
        Some(last) => Some(
            Reach {
                first: match spec_first_many(parameters, 0) {
                    Some(many) => if many <= last {
                        many as usize
                    } else {
                        last as usize
                    },
                    None => last as usize,
                },
                last: last as usize,
            },
        ),
    }
}

/// BO-5, by what runs: with some number of words from `words` on, [`share`]
/// gives the word `word` to the parameter `at`.
pub open spec fn spec_comes_to(word: int, words: int, parameters: Seq<Fill>, at: int) -> bool {
    exists|all: int|
        words <= all <= usize::MAX && (#[trigger] spec_share(all, parameters) matches Ok(shares)
            && 0 <= at < shares.len() && shares[at].from <= word < shares[at].to)
}

/// BO-6. Whether a text is digits of ASCII and not empty.
pub closed spec fn spec_digits(bytes: Seq<u8>) -> bool {
    bytes.len() > 0 && forall|i: int| 0 <= i < bytes.len() ==> b'0' <= #[trigger] bytes[i] <= b'9'
}

/// BO-6. What digits count to, the last one the ones.
pub closed spec fn spec_amount(digits: Seq<u8>) -> int
    decreases digits.len(),
{
    if digits.len() == 0 {
        0
    } else {
        10 * spec_amount(digits.drop_last()) + (digits.last() - b'0')
    }
}

/// BO-6. The whole number a text writes.
pub closed spec fn spec_whole_number(bytes: Seq<u8>) -> Option<int> {
    let minus = bytes.len() > 0 && bytes[0] == b'-';
    let digits = if minus {
        bytes.drop_first()
    } else {
        bytes
    };
    if !spec_digits(digits) || spec_amount(digits) > LARGEST_WHOLE {
        None
    } else if minus {
        Some(-spec_amount(digits))
    } else {
        Some(spec_amount(digits))
    }
}

/// BO-6. How a number that is not below zero is written, for the lemma that
/// reads it back.
pub open spec fn spec_written(number: nat) -> Seq<u8>
    decreases number,
{
    if number < 10 {
        seq![(0x30 + number) as u8]
    } else {
        spec_written(number / 10).push((0x30 + number % 10) as u8)
    }
}

/// BO-15. Whether a word is this one, which is in lower case, with its letters
/// in any case.
pub closed spec fn spec_says(word: Seq<u8>, lower: Seq<u8>) -> bool
    decreases word.len(),
{
    word.len() == lower.len() && (word.len() == 0 || spec_says(word.drop_last(), lower.drop_last())
        && (word.last() == lower.last() || b'A' <= word.last() <= b'Z' && word.last() + 0x20
        == lower.last()))
}

/// BO-15. The boolean a word says.
pub closed spec fn spec_truth(word: Seq<u8>) -> Option<bool> {
    if spec_says(word, seq![b't', b'r', b'u', b'e']) || spec_says(word, seq![b'y', b'e', b's']) {
        Some(true)
    } else if spec_says(word, seq![b'f', b'a', b'l', b's', b'e']) || spec_says(
        word,
        seq![b'n', b'o'],
    ) {
        Some(false)
    } else {
        None
    }
}

/// BO-15, in literal terms: the byte is one of the two of a letter.
pub open spec fn spec_either(byte: u8, large: u8, small: u8) -> bool {
    byte == large || byte == small
}

/// BO-7. Whether a word can be read as a kind.
pub open spec fn spec_reads(kind: Kind, word: WordFacts) -> bool {
    match kind {
        Kind::Text => true,
        _ => !word.mixed && match kind {
            Kind::Literal { equal, text } => equal && (text || !word.quoted) && !word.mentioned,
            Kind::Integer => word.integer && !word.mentioned,
            Kind::Boolean => word.boolean && !word.mentioned,
            Kind::ServerName => word.server_name && !word.mentioned,
            Kind::User => word.user,
            Kind::RoomAlias => word.room_alias,
            Kind::Room => word.room,
            Kind::Event => word.event,
            Kind::Text => true,
        },
    }
}

/// BO-7. Which kind goes first: the one with the lower number.
pub open spec fn spec_order(kind: Kind, quoted: bool) -> int {
    match kind {
        Kind::Literal { .. } => 0,
        Kind::Text => if quoted {
            1
        } else {
            9
        },
        Kind::Integer => 2,
        Kind::Boolean => 3,
        Kind::User => 4,
        Kind::RoomAlias => 5,
        Kind::Room => 6,
        Kind::Event => 7,
        Kind::ServerName => 8,
    }
}

/// BO-7. The variant a word is, by a walk over them: one that goes before the
/// best so far takes over.
pub closed spec fn spec_fit(kinds: Seq<Kind>, word: WordFacts) -> Option<int>
    decreases kinds.len(),
{
    if kinds.len() == 0 {
        None
    } else {
        let before = spec_fit(kinds.drop_last(), word);
        if !spec_reads(kinds.last(), word) {
            before
        } else {
            match before {
                None => Some(kinds.len() - 1),
                Some(best) => if spec_order(kinds.last(), word.quoted) < spec_order(
                    kinds[best],
                    word.quoted,
                ) {
                    Some(kinds.len() - 1)
                } else {
                    before
                },
            }
        }
    }
}

/// BO-7. A word of which nothing is known, for the values below.
pub open spec fn spec_some_word() -> WordFacts {
    WordFacts {
        quoted: false,
        mentioned: false,
        mixed: false,
        integer: false,
        boolean: false,
        user: false,
        room_alias: false,
        room: false,
        event: false,
        server_name: false,
    }
}

/// BO-8. Whether `key` is one of the parameters'.
pub open(crate) spec fn spec_has_key(parameters: Seq<ParameterFacts>, key: u64) -> bool
    decreases parameters.len(),
{
    parameters.len() > 0 && (parameters.last().key == key || spec_has_key(
        parameters.drop_last(),
        key,
    ))
}

/// BO-8. Which parameters are kept, by a walk over them that ends at the first
/// one a command must not have.
pub open(crate) spec fn spec_kept(parameters: Seq<ParameterFacts>) -> Option<Seq<usize>>
    decreases parameters.len(),
{
    if parameters.len() == 0 {
        Some(Seq::empty())
    } else {
        let last = parameters.last();
        match spec_kept(parameters.drop_last()) {
            None => None,
            Some(before) => if spec_has_key(parameters.drop_last(), last.key) {
                None
            } else if last.readable {
                if !last.default_fits {
                    None
                } else if last.optional && !last.typable {
                    Some(before)
                } else {
                    Some(before.push((parameters.len() - 1) as usize))
                }
            } else if last.optional {
                Some(before)
            } else {
                None
            },
        }
    }
}

/// BO-8 and BO-9, in literal terms: the places stand in their order, each
/// once.
pub open spec fn spec_rising(list: Seq<usize>) -> bool {
    forall|k: int, l: int| 0 <= k < l < list.len() ==> #[trigger] list[k] < #[trigger] list[l]
}

/// BO-9. Whether one of the descriptions in the list is of the bot and the name
/// of `command`.
pub closed spec fn spec_listed(
    described: Seq<Described>,
    list: Seq<usize>,
    command: BotCommand,
) -> bool
    decreases list.len(),
{
    list.len() > 0 && (described[list.last() as int].command.bot == command.bot
        && described[list.last() as int].command.name == command.name || spec_listed(
        described,
        list.drop_last(),
        command,
    ))
}

/// BO-9. The descriptions that are offered, by a walk over them.
pub closed spec fn spec_offered(described: Seq<Described>) -> Seq<usize>
    decreases described.len(),
{
    if described.len() == 0 {
        Seq::empty()
    } else {
        let last = described.last();
        let before = spec_offered(described.drop_last());
        if last.joined && last.usable && !spec_listed(described, before, last.command) {
            before.push((described.len() - 1) as usize)
        } else {
            before
        }
    }
}

/// BO-9, in literal terms: the bot is in the room, the command is usable, and
/// no such description of the same command stands before it.
pub open spec fn spec_is_offered(described: Seq<Described>, at: int) -> bool {
    &&& 0 <= at < described.len() && described[at].joined && described[at].usable
    &&& forall|i: int|
        0 <= i < at && (#[trigger] described[i]).joined && described[i].usable
            ==> described[i].command.bot != described[at].command.bot || described[i].command.name
            != described[at].command.name
}

/// BO-10. Whether what was typed fits a command: it has this name, and it is
/// the bot's that was named, if one was.
pub open spec fn spec_meant(command: BotCommand, asked: Asked, name: u64) -> bool {
    &&& command.name == name
    &&& match asked {
        Asked::Plain => true,
        Asked::Local(local) => command.local == local,
        Asked::Bot(bot) => command.bot == bot,
        Asked::Nobody => false,
    }
}

/// BO-10, in literal terms: the command described at `at` is offered, and what
/// was typed fits it.
pub open spec fn spec_is_meant(
    described: Seq<Described>,
    at: int,
    asked: Asked,
    name: u64,
) -> bool {
    spec_is_offered(described, at) && spec_meant(described[at].command, asked, name)
}

/// BO-10. The first of `places`, from the one at `from` on, whose command can
/// be meant. `places` are those that are offered.
pub closed spec fn spec_first_meant(
    described: Seq<Described>,
    places: Seq<usize>,
    asked: Asked,
    name: u64,
    from: int,
) -> Option<int>
    decreases places.len() - from,
{
    if !(0 <= from < places.len()) {
        None
    } else if spec_meant(described[places[from] as int].command, asked, name) {
        Some(places[from] as int)
    } else {
        spec_first_meant(described, places, asked, name, from + 1)
    }
}

/// BO-10 and BO-12. Whether the command at one of `places`, from the one at
/// `from` on, can be meant and is not `bot`'s.
pub closed spec fn spec_another_meant(
    described: Seq<Described>,
    places: Seq<usize>,
    asked: Asked,
    name: u64,
    bot: u64,
    from: int,
) -> bool
    decreases places.len() - from,
{
    0 <= from < places.len() && (spec_meant(described[places[from] as int].command, asked, name)
        && described[places[from] as int].command.bot != bot || spec_another_meant(
        described,
        places,
        asked,
        name,
        bot,
        from + 1,
    ))
}

/// BO-10. What a name means.
pub closed spec fn spec_resolve(
    own: bool,
    asked: Asked,
    name: u64,
    described: Seq<Described>,
) -> Resolved {
    if own && asked is Plain {
        Resolved::Own
    } else {
        let places = spec_offered(described);
        match spec_first_meant(described, places, asked, name, 0) {
            None => Resolved::Unknown,
            Some(at) => if spec_another_meant(
                described,
                places,
                asked,
                name,
                described[at].command.bot,
                0,
            ) {
                Resolved::Ambiguous
            } else {
                Resolved::Bot(at as usize)
            },
        }
    }
}

/// BO-12. What the shell passes to [`resolve`] once the user has typed a
/// command in this form.
pub open spec fn spec_asked(form: Written, command: BotCommand) -> Asked {
    match form {
        Written::Name => Asked::Plain,
        Written::Local => Asked::Local(command.local),
        Written::Whole => Asked::Bot(command.bot),
    }
}

/// BO-12. The shortest form that means the command described at `at`, by what
/// stands in its way.
pub closed spec fn spec_form(own: bool, at: int, described: Seq<Described>) -> Option<Written> {
    let command = described[at].command;
    let places = spec_offered(described);
    if !(0 <= at < described.len()) || spec_first_meant(
        described,
        places,
        Asked::Bot(command.bot),
        command.name,
        0,
    ) != Some(at) {
        None
    } else if !own && !spec_another_meant(
        described,
        places,
        Asked::Plain,
        command.name,
        command.bot,
        0,
    ) {
        Some(Written::Name)
    } else if !spec_another_meant(
        described,
        places,
        Asked::Local(command.local),
        command.name,
        command.bot,
        0,
    ) {
        Some(Written::Local)
    } else {
        Some(Written::Whole)
    }
}

/// BO-13. Whether each byte of a key from `at` on is a letter, a digit or a `-`
/// of ASCII.
pub closed spec fn spec_key_from(key: Seq<u8>, at: int) -> bool
    decreases key.len() - at,
{
    at >= key.len() || (b'a' <= key[at] <= b'z' || b'A' <= key[at] <= b'Z' || b'0' <= key[at]
        <= b'9' || key[at] == b'-') && spec_key_from(key, at + 1)
}

/// BO-13. Whether a key can be typed as a flag.
pub closed spec fn spec_key_typable(key: Seq<u8>) -> bool {
    key.len() > 0 && key[0] != b'-' && spec_key_from(key, 0)
}

/// BO-13. Whether a character starts at `at` that is not seen or that turns the
/// direction of the text about it, by its bytes in UTF-8. Those that are white
/// space too are also in component 114's list.
pub closed spec fn spec_hides(name: Seq<u8>, at: int) -> bool {
    ||| at + 1 < name.len() && {
        ||| name[at] == 0xc2u8 && (0x80u8 <= name[at + 1] <= 0x9fu8 || name[at + 1] == 0xadu8)
        ||| name[at] == 0xd8u8 && name[at + 1] == 0x9cu8
    }
    ||| at + 2 < name.len() && {
        ||| name[at] == 0xe1u8 && name[at + 1] == 0xa0u8 && name[at + 2] == 0x8eu8
        ||| name[at] == 0xe2u8 && name[at + 1] == 0x80u8 && (0x8bu8 <= name[at + 2] <= 0x8fu8
            || 0xa8u8 <= name[at + 2] <= 0xaeu8)
        ||| name[at] == 0xe2u8 && name[at + 1] == 0x81u8 && 0xa0u8 <= name[at + 2] <= 0xafu8
        ||| name[at] == 0xefu8 && name[at + 1] == 0xb8u8 && 0x80u8 <= name[at + 2] <= 0x8fu8
        ||| name[at] == 0xefu8 && name[at + 1] == 0xbbu8 && name[at + 2] == 0xbfu8
    }
    ||| at + 3 < name.len() && name[at] == 0xf3u8 && name[at + 1] == 0xa0u8 && 0x80u8 <= name[at
        + 2] <= 0xbfu8 && 0x80u8 <= name[at + 3] <= 0xbfu8
}

/// BO-13. Whether a name holds from `at` on no `@`, no white space of either
/// sort that component 114 knows, no control byte and none of the characters of
/// [`spec_hides`].
pub closed spec fn spec_name_from(name: Seq<u8>, at: int) -> bool
    decreases name.len() - at,
{
    at >= name.len() || name[at] != b'@' && !spec_space(name[at]) && spec_wide(name, at) == 0
        && !spec_hides(name, at) && 0x20u8 <= name[at] && name[at] != 0x7fu8 && spec_name_from(
        name,
        at + 1,
    )
}

/// BO-13. Whether a command's name, or a bot's localpart, can be typed.
pub closed spec fn spec_name_typable(name: Seq<u8>) -> bool {
    name.len() > 0 && name[0] != b'/' && spec_name_from(name, 0)
}

/// BO-13. Whether the byte at `at` is one of those that follow the first of a
/// character in UTF-8.
pub open spec fn spec_follows(name: Seq<u8>, at: int) -> bool {
    at < name.len() && 0x80 <= name[at] <= 0xbf
}

/// BO-13, in literal terms: the number of the character that starts at `at`, by
/// UTF-8's rule, and none where none does.
pub open spec fn spec_character(name: Seq<u8>, at: int) -> Option<int> {
    let first = name[at];
    if first < 0x80 {
        Some(first as int)
    } else if 0xc2 <= first <= 0xdf && spec_follows(name, at + 1) {
        Some((first - 0xc0) * 0x40 + (name[at + 1] - 0x80))
    } else if 0xe0 <= first <= 0xef && spec_follows(name, at + 1) && spec_follows(name, at + 2) && (
    first == 0xe0 ==> name[at + 1] >= 0xa0) {
        Some((first - 0xe0) * 0x1000 + (name[at + 1] - 0x80) * 0x40 + (name[at + 2] - 0x80))
    } else if 0xf0 <= first <= 0xf4 && spec_follows(name, at + 1) && spec_follows(name, at + 2)
        && spec_follows(name, at + 3) && (first == 0xf0 ==> name[at + 1] >= 0x90) {
        Some(
            (first - 0xf0) * 0x40000 + (name[at + 1] - 0x80) * 0x1000 + (name[at + 2] - 0x80) * 0x40
                + (name[at + 3] - 0x80),
        )
    } else {
        None
    }
}

/// BO-13, in literal terms: the character of this number is a control, white
/// space, or one of those that are not seen or that turn the direction of the
/// text about them.
pub open spec fn spec_not_in_a_name(character: int) -> bool {
    ||| character <= 0x20
    ||| 0x7f <= character <= 0xa0
    ||| character == 0xad
    ||| character == 0x61c
    ||| character == 0x1680
    ||| character == 0x180e
    ||| 0x2000 <= character <= 0x200f
    ||| 0x2028 <= character <= 0x202f
    ||| 0x205f <= character <= 0x206f
    ||| character == 0x3000
    ||| 0xfe00 <= character <= 0xfe0f
    ||| character == 0xfeff
    ||| 0xe0000 <= character <= 0xe0fff
}

/// BO-14. What an optional parameter takes as a flag.
pub closed spec fn spec_takes(shape: Shape) -> Takes {
    if shape.array {
        Takes::Many
    } else if shape.boolean && !shape.default_true {
        Takes::Nothing
    } else {
        Takes::One
    }
}

/// BO-14. How many words a required parameter takes.
pub closed spec fn spec_fill(shape: Shape) -> Fill {
    if shape.array {
        Fill::Many
    } else if shape.text {
        Fill::Text
    } else {
        Fill::One
    }
}

/// Why the rest of a draft has no words to share out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BrokenWords {
    /// The offset or the mentions are not the draft's.
    Malformed,
    /// The quotation that starts at `start` is not closed.
    Unclosed {
        /// How many words stand before it.
        before: usize,
        /// The offset of its mark.
        start: usize,
    },
    /// Something stands right behind the closing mark of a quotation.
    Behind {
        /// How many words stand before the quotation.
        before: usize,
        /// The offset of its first mark.
        start: usize,
        /// The offset of what stands behind its last.
        at: usize,
    },
}

/// Where a word ends.
pub ghost enum WordReach {
    /// At this offset.
    At(int),
    /// Nowhere: it is a quotation without an end.
    Unclosed,
    /// It is a quotation, and something stands right behind it, here.
    Behind(int),
}

/// How many words a required parameter takes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Fill {
    /// Exactly one.
    One,
    /// One or more, each a value of its own: an array.
    Many,
    /// One, or, where it is the last parameter and none is an array, all that
    /// are left: a free string.
    Text,
}

/// The words of one parameter, from the word `from` up to the word `to`, which
/// is not one of them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Share {
    /// Its first word, by its place among the words.
    pub from: usize,
    /// The place behind its last word.
    pub to: usize,
}

/// Why words do not go round.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Misfit {
    /// Too few: this parameter is the first without a word.
    Missing {
        /// Its place among the parameters.
        parameter: usize,
    },
    /// Too many: this word is the first that no parameter takes.
    TooMany {
        /// Its place among the words.
        word: usize,
    },
}

/// The parameters a word may be for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Reach {
    /// The earliest that it may still come to once more words are typed behind
    /// it, by its place.
    pub first: usize,
    /// The one it is for as things stand, by its place.
    pub last: usize,
}

/// What the type of a parameter is, as far as the number of its words goes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    /// Whether it is an array. Then `boolean` and `text` say nothing.
    pub array: bool,
    /// Whether it is a boolean, and no union.
    pub boolean: bool,
    /// Whether it is a free string, and no union.
    pub text: bool,
    /// Whether the parameter has a default, and it is `true`.
    pub default_true: bool,
}

/// The largest integer Matrix's canonical JSON holds, 2^53 - 1. The smallest is
/// as far below zero.
pub const LARGEST_WHOLE: i64 = 9_007_199_254_740_991;

/// One variant of a parameter's type. A type that is no union has one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One fixed value.
    Literal {
        /// Whether the word is that value: a text by its bytes, a number by what
        /// [`whole_number`] reads and a boolean by what [`truth`] reads.
        equal: bool,
        /// Whether that value is a text, and no number and no boolean.
        text: bool,
    },
    /// A whole number.
    Integer,
    /// True or false.
    Boolean,
    /// A user ID.
    User,
    /// A room alias.
    RoomAlias,
    /// A room ID.
    Room,
    /// An event ID.
    Event,
    /// A server name.
    ServerName,
    /// Any text.
    Text,
}

/// What a word can be read as.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct WordFacts {
    /// Whether it was typed in quotation marks. Never of a word that is a
    /// mention or has a part of one.
    pub quoted: bool,
    /// Whether it is a mention ([`Holds::Mention`](crate::command::Holds)).
    pub mentioned: bool,
    /// Whether it is a part of a mention, or one with something beside it
    /// ([`Holds::Mixed`](crate::command::Holds)). Of such a word nothing below
    /// counts: it is a text.
    pub mixed: bool,
    /// Whether its text is a whole number ([`whole_number`]).
    pub integer: bool,
    /// Whether its text is a boolean ([`truth`]).
    pub boolean: bool,
    /// Whether it is a user's mention, or its text a user ID.
    pub user: bool,
    /// Whether it is a room's mention with an alias, or its text one.
    pub room_alias: bool,
    /// Whether it names a room by its ID. Not where it names an event of it.
    pub room: bool,
    /// Whether it names an event: a link to one, which names no room here.
    pub event: bool,
    /// Whether its text is a server name.
    pub server_name: bool,
}

/// What a description says of one parameter.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ParameterFacts {
    /// The shell's number for its key as it is typed, in which every byte that
    /// is no letter, no digit and no `-` of ASCII is a `-`, and the `-` in front
    /// are left out. Two keys that are typed alike have one number.
    pub key: u64,
    /// Whether the command does without it.
    pub optional: bool,
    /// Whether Kyubi knows its type.
    pub readable: bool,
    /// Whether it has no default, or one of its type. Of a parameter that is
    /// not `readable` this says nothing.
    pub default_fits: bool,
    /// Whether its key can be typed as a flag ([`key_typable`]). Of a parameter
    /// that is not `optional` this says nothing, as its key is never typed.
    pub typable: bool,
}

/// A command of a bot.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct BotCommand {
    /// The shell's number for the bot, one for each user ID.
    pub bot: u64,
    /// The shell's number for the localpart of the bot's user ID. Two bots of
    /// two servers may share one, and one bot has one.
    pub local: u64,
    /// The shell's number for the name as it is typed. Two names that are
    /// typed alike have one number, and two that differ in the case of a letter
    /// have two.
    pub name: u64,
}

/// Which bot was named behind a command's name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// None: `/name`.
    Plain,
    /// Those with this localpart: `/name@localpart`.
    Local(u64),
    /// This one: `/name@localpart:server`.
    Bot(u64),
    /// One that fits no bot of the room.
    Nobody,
}

/// How the menu writes a bot's command.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Written {
    /// `/name`.
    Name,
    /// `/name@localpart`.
    Local,
    /// `/name@localpart:server`.
    Whole,
}

/// One description of a command in a room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Described {
    /// Whose command it is and what it is called.
    pub command: BotCommand,
    /// Whether the bot is joined to the room.
    pub joined: bool,
    /// Whether [`kept`] had an answer and [`name_typable`] is true of its name
    /// and of the bot's localpart.
    pub usable: bool,
}

/// What a command's name means.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Resolved {
    /// The command of Kyubi or of one of its modules.
    Own,
    /// The bot's command described at this place.
    Bot(usize),
    /// Commands of several bots: the user has to name one, or name it whole.
    Ambiguous,
    /// None.
    Unknown,
}

/// What has been cut into words before `at`: [`spec_parted`], up to `at`.
spec fn spec_parted_to(
    text: Seq<u8>,
    mentions: Seq<Mention>,
    from: int,
    at: int,
    words: Seq<Span>,
) -> bool {
    &&& forall|i: int|
        0 <= i < words.len() ==> from <= (#[trigger] words[i]).start < words[i].end <= at
    &&& forall|i: int, j: int|
        0 <= i < j < words.len() ==> (#[trigger] words[i]).end < (#[trigger] words[j]).start
    &&& forall|b: int|
        from <= b < at && !(#[trigger] spec_in_a_word(words, b)) ==> spec_gap(text, mentions, b)
    &&& forall|i: int, b: int|
        0 <= i < words.len() && (#[trigger] words[i]).start <= b < words[i].end
            && #[trigger] spec_gap(text, mentions, b) ==> spec_marked(text, mentions, words[i])
}

/// [`spec_gap`] is what parts two words.
proof fn lemma_gap(text: Seq<u8>, mentions: Seq<Mention>, at: int)
    requires
        0 <= at < text.len(),
    ensures
        spec_gap(text, mentions, at) <==> spec_break(text, mentions, at),
{
    lemma_covered(mentions, at);
}

/// White space behind the words stands outside them.
proof fn lemma_parted_gap(
    text: Seq<u8>,
    mentions: Seq<Mention>,
    from: int,
    at: int,
    start: int,
    words: Seq<Span>,
)
    requires
        0 <= from <= at <= start <= text.len(),
        spec_parted_to(text, mentions, from, at, words),
        forall|i: int| at <= i < start ==> #[trigger] spec_break(text, mentions, i),
    ensures
        spec_parted_to(text, mentions, from, start, words),
{
    assert forall|b: int|
        from <= b < start && !(#[trigger] spec_in_a_word(words, b)) implies spec_gap(
        text,
        mentions,
        b,
    ) by {
        if b >= at {
            lemma_gap(text, mentions, b);
        }
    }
}

/// One word more, which is in marks or holds no white space.
proof fn lemma_parted_word(
    text: Seq<u8>,
    mentions: Seq<Mention>,
    from: int,
    start: int,
    words: Seq<Span>,
    word: Span,
)
    requires
        0 <= from <= start < word.end <= text.len(),
        word.start == start,
        spec_parted_to(text, mentions, from, start, words),
        words.len() > 0 ==> words.last().end < start,
        spec_marked(text, mentions, word) || forall|i: int|
            start <= i < word.end ==> !#[trigger] spec_break(text, mentions, i),
    ensures
        spec_parted_to(text, mentions, from, word.end as int, words.push(word)),
{
    let more = words.push(word);
    assert forall|b: int|
        from <= b < word.end && !(#[trigger] spec_in_a_word(more, b)) implies spec_gap(
        text,
        mentions,
        b,
    ) by {
        if b >= start {
            assert(more[words.len() as int].start <= b < more[words.len() as int].end);
        } else if spec_in_a_word(words, b) {
            let i = choose|i: int|
                0 <= i < words.len() && (#[trigger] words[i]).start <= b < words[i].end;
            assert(more[i].start <= b < more[i].end);
        }
    }
    assert forall|i: int, b: int|
        0 <= i < more.len() && (#[trigger] more[i]).start <= b < more[i].end && #[trigger] spec_gap(
            text,
            mentions,
            b,
        ) implies spec_marked(text, mentions, more[i]) by {
        if i >= words.len() {
            lemma_gap(text, mentions, b);
        }
    }
    assert forall|i: int, j: int| 0 <= i < j < more.len() implies (#[trigger] more[i]).end < (
    #[trigger] more[j]).start by {}
}

/// [`spec_first_many`] with quantifiers.
proof fn lemma_first_many(parameters: Seq<Fill>, at: int)
    requires
        0 <= at,
    ensures
        match spec_first_many(parameters, at) {
            Some(many) => at <= many < parameters.len() && parameters[many] is Many && forall|
                i: int,
            |
                at <= i < many ==> !(#[trigger] parameters[i] is Many),
            None => forall|i: int|
                at <= i < parameters.len() ==> !(#[trigger] parameters[i] is Many),
        },
    decreases parameters.len() - at,
{
    if at < parameters.len() && !(parameters[at] is Many) {
        lemma_first_many(parameters, at + 1);
    }
}

/// The first parameter that takes any number of words (BO-3).
fn first_many(parameters: &[Fill]) -> (r: Option<usize>)
    ensures
        match r {
            Some(many) => spec_first_many(parameters@, 0) == Some(many as int),
            None => spec_first_many(parameters@, 0) is None,
        },
{
    let mut at: usize = 0;
    while at < parameters.len()
        invariant
            at <= parameters@.len(),
            spec_first_many(parameters@, 0) == spec_first_many(parameters@, at as int),
        decreases parameters@.len() - at,
    {
        if matches!(parameters[at], Fill::Many) {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// The parameter that takes the words left over (BO-3).
fn taker(parameters: &[Fill]) -> (r: Option<usize>)
    ensures
        match r {
            Some(taker) => spec_taker(parameters@) == Some(taker as int),
            None => spec_taker(parameters@) is None,
        },
{
    let many = first_many(parameters);
    if many.is_some() {
        many
    } else if !parameters.is_empty() && matches!(parameters[parameters.len() - 1], Fill::Text) {
        Some(parameters.len() - 1)
    } else {
        None
    }
}

/// [`spec_fit`] with quantifiers (BO-7).
proof fn lemma_fit(kinds: Seq<Kind>, word: WordFacts)
    ensures
        match spec_fit(kinds, word) {
            None => forall|i: int| 0 <= i < kinds.len() ==> !spec_reads(#[trigger] kinds[i], word),
            Some(at) => 0 <= at < kinds.len() && spec_reads(kinds[at], word) && forall|i: int|
                0 <= i < kinds.len() && spec_reads(#[trigger] kinds[i], word) ==> spec_order(
                    kinds[at],
                    word.quoted,
                ) < spec_order(kinds[i], word.quoted) || spec_order(kinds[i], word.quoted)
                    == spec_order(kinds[at], word.quoted) && at <= i,
        },
    decreases kinds.len(),
{
    if kinds.len() > 0 {
        let less = kinds.drop_last();
        lemma_fit(less, word);
        assert forall|i: int| 0 <= i < less.len() implies #[trigger] kinds[i] == less[i] by {}
    }
}

/// Whether a word can be read as a kind (BO-7).
fn reads(kind: Kind, word: WordFacts) -> (r: bool)
    ensures
        r == spec_reads(kind, word),
{
    match kind {
        Kind::Text => true,
        Kind::Literal { equal, text } => !word.mixed && equal && (text || !word.quoted)
            && !word.mentioned,
        Kind::Integer => !word.mixed && word.integer && !word.mentioned,
        Kind::Boolean => !word.mixed && word.boolean && !word.mentioned,
        Kind::ServerName => !word.mixed && word.server_name && !word.mentioned,
        Kind::User => !word.mixed && word.user,
        Kind::RoomAlias => !word.mixed && word.room_alias,
        Kind::Room => !word.mixed && word.room,
        Kind::Event => !word.mixed && word.event,
    }
}

/// Which kind goes first: the one with the lower number (BO-7).
fn order(kind: Kind, quoted: bool) -> (r: u8)
    ensures
        r == spec_order(kind, quoted),
{
    match kind {
        Kind::Literal { .. } => 0,
        Kind::Text => if quoted {
            1
        } else {
            9
        },
        Kind::Integer => 2,
        Kind::Boolean => 3,
        Kind::User => 4,
        Kind::RoomAlias => 5,
        Kind::Room => 6,
        Kind::Event => 7,
        Kind::ServerName => 8,
    }
}

/// What digits and one more come to (BO-6).
proof fn lemma_amount_push(digits: Seq<u8>, digit: u8)
    ensures
        spec_amount(digits.push(digit)) == 10 * spec_amount(digits) + (digit - b'0'),
{
    assert(digits.push(digit).drop_last() =~= digits);
}

/// Digits in front of others come to no more than all of them (BO-6).
proof fn lemma_amount_grows(digits: Seq<u8>, upto: int)
    requires
        0 <= upto <= digits.len(),
        forall|i: int| 0 <= i < digits.len() ==> b'0' <= #[trigger] digits[i] <= b'9',
    ensures
        0 <= spec_amount(digits.take(upto)) <= spec_amount(digits),
    decreases digits.len(),
{
    if digits.len() > 0 {
        let less = digits.drop_last();
        lemma_amount_grows(less, 0);
        if upto == digits.len() {
            assert(digits.take(upto) =~= digits);
        } else {
            lemma_amount_grows(less, upto);
            assert(less.take(upto) =~= digits.take(upto));
        }
    }
}

/// What the digits from `from` on come to, if there is one and nothing else,
/// and it is not too large (BO-6).
fn amount(bytes: &[u8], from: usize) -> (r: Option<i64>)
    requires
        from <= bytes@.len(),
    ensures
        ({
            let digits = bytes@.skip(from as int);
            match r {
                Some(amount) => spec_digits(digits) && spec_amount(digits) == amount && 0 <= amount
                    <= LARGEST_WHOLE,
                None => !spec_digits(digits) || spec_amount(digits) > LARGEST_WHOLE,
            }
        }),
{
    let ghost digits = bytes@.skip(from as int);
    let mut amount: i64 = 0;
    let mut at = from;
    if at >= bytes.len() {
        return None;
    }
    while at < bytes.len()
        invariant
            from <= at <= bytes@.len(),
            digits == bytes@.skip(from as int),
            forall|i: int| 0 <= i < at - from ==> b'0' <= #[trigger] digits[i] <= b'9',
            amount == spec_amount(digits.take(at - from)),
            0 <= amount <= LARGEST_WHOLE,
        decreases bytes@.len() - at,
    {
        let byte = bytes[at];
        assert(digits[at - from] == byte);
        if !(b'0' <= byte && byte <= b'9') {
            return None;
        }
        amount = 10 * amount + i64::from(byte - b'0');
        proof {
            let next = digits.take(at - from + 1);
            assert(next =~= digits.take(at - from).push(byte));
            lemma_amount_push(digits.take(at - from), byte);
            if spec_digits(digits) {
                lemma_amount_grows(digits, at - from + 1);
            }
        }
        if amount > LARGEST_WHOLE {
            return None;
        }
        at += 1;
    }
    proof {
        assert(digits.take(at - from) =~= digits);
    }
    Some(amount)
}

/// Whether a byte is a letter, given in lower case, in either case (BO-15).
fn is_letter(byte: u8, lower: u8) -> (r: bool)
    requires
        b'a' <= lower <= b'z',
    ensures
        r == (byte == lower || b'A' <= byte <= b'Z' && byte + 0x20 == lower),
        r == spec_either(byte, (lower - 0x20) as u8, lower),
{
    byte == lower || byte == lower - 0x20
}

/// [`spec_has_key`] with a quantifier (BO-8).
proof fn lemma_has_key(parameters: Seq<ParameterFacts>, key: u64)
    ensures
        spec_has_key(parameters, key) <==> exists|i: int|
            0 <= i < parameters.len() && (#[trigger] parameters[i]).key == key,
    decreases parameters.len(),
{
    if parameters.len() > 0 {
        let less = parameters.drop_last();
        lemma_has_key(less, key);
        assert forall|i: int| 0 <= i < less.len() implies #[trigger] parameters[i] == less[i] by {}
    }
}

/// A place behind those of a list goes to its end (BO-8 and BO-9).
pub(crate) proof fn lemma_push(list: Seq<usize>, place: usize)
    ensures
        forall|i: usize| #[trigger]
            list.push(place).contains(i) <==> list.contains(i) || i == place,
        spec_rising(list) && (forall|i: usize| #[trigger] list.contains(i) ==> i < place)
            ==> spec_rising(list.push(place)),
{
    let more = list.push(place);
    assert forall|i: usize| #[trigger] more.contains(i) <==> list.contains(i) || i == place by {
        if list.contains(i) {
            let k = choose|k: int| 0 <= k < list.len() && list[k] == i;
            assert(more[k] == i);
        }
        assert(more[list.len() as int] == place);
        if more.contains(i) {
            let k = choose|k: int| 0 <= k < more.len() && more[k] == i;
        }
    }
    if spec_rising(list) && (forall|i: usize| #[trigger] list.contains(i) ==> i < place) {
        assert forall|k: int, l: int| 0 <= k < l < more.len() implies #[trigger] more[k]
            < #[trigger] more[l] by {
            assert(list.contains(list[k]));
        }
    }
}

/// Why a command is hidden, with quantifiers (BO-8).
spec fn spec_hidden(parameters: Seq<ParameterFacts>) -> bool {
    ||| exists|i: int, j: int|
        0 <= i < j < parameters.len() && (#[trigger] parameters[i]).key == (
        #[trigger] parameters[j]).key
    ||| exists|i: int|
        0 <= i < parameters.len() && !(#[trigger] parameters[i]).readable && !parameters[i].optional
    ||| exists|i: int|
        0 <= i < parameters.len() && (#[trigger] parameters[i]).readable
            && !parameters[i].default_fits
}

/// [`spec_kept`] with quantifiers (BO-8).
proof fn lemma_kept(parameters: Seq<ParameterFacts>)
    requires
        parameters.len() <= usize::MAX,
    ensures
        spec_kept(parameters) is None <==> spec_hidden(parameters),
        spec_kept(parameters) matches Some(list) ==> spec_rising(list) && forall|i: usize|
         #[trigger]
            list.contains(i) <==> i < parameters.len() && parameters[i as int].readable && (
            parameters[i as int].typable || !parameters[i as int].optional),
    decreases parameters.len(),
{
    if parameters.len() > 0 {
        let less = parameters.drop_last();
        let last = parameters.last();
        lemma_kept(less);
        lemma_has_key(less, last.key);
        assert forall|i: int| 0 <= i < less.len() implies #[trigger] parameters[i] == less[i] by {}
        if let Some(before) = spec_kept(less) {
            lemma_push(before, (parameters.len() - 1) as usize);
        }
    }
}

/// A required parameter of a command that may be shown is kept (BO-8).
pub(crate) proof fn lemma_required_is_kept(parameters: Seq<ParameterFacts>, required: int)
    requires
        parameters.len() <= usize::MAX,
        spec_kept(parameters) is Some,
        0 <= required < parameters.len(),
        !parameters[required].optional,
    ensures
        spec_kept(parameters)->Some_0.contains(required as usize),
{
    lemma_kept(parameters);
    assert(parameters[required].readable);
}

/// Whether one of the first `upto` parameters has this key (BO-8).
fn has_key(parameters: &[ParameterFacts], upto: usize, key: u64) -> (r: bool)
    requires
        upto <= parameters@.len(),
    ensures
        r == spec_has_key(parameters@.take(upto as int), key),
{
    let ghost before = parameters@.take(upto as int);
    let mut i: usize = 0;
    while i < upto
        invariant
            i <= upto <= parameters@.len(),
            before == parameters@.take(upto as int),
            forall|k: int| 0 <= k < i ==> (#[trigger] before[k]).key != key,
        decreases upto - i,
    {
        if parameters[i].key == key {
            proof {
                assert(before[i as int].key == key);
                lemma_has_key(before, key);
            }
            return true;
        }
        i += 1;
    }
    proof {
        lemma_has_key(before, key);
    }
    false
}

/// [`spec_listed`] with a quantifier (BO-9).
proof fn lemma_listed(described: Seq<Described>, list: Seq<usize>, command: BotCommand)
    ensures
        spec_listed(described, list, command) <==> exists|k: int|
            0 <= k < list.len() && described[(#[trigger] list[k]) as int].command.bot == command.bot
                && described[list[k] as int].command.name == command.name,
    decreases list.len(),
{
    if list.len() > 0 {
        let less = list.drop_last();
        lemma_listed(described, less, command);
        assert forall|k: int| 0 <= k < less.len() implies #[trigger] list[k] == less[k] by {}
    }
}

/// [`spec_offered`] by what [`spec_is_offered`] says (BO-9).
proof fn lemma_offered(described: Seq<Described>)
    requires
        described.len() <= usize::MAX,
    ensures
        spec_rising(spec_offered(described)),
        forall|i: usize| #[trigger]
            spec_offered(described).contains(i) <==> spec_is_offered(described, i as int),
    decreases described.len(),
{
    if described.len() > 0 {
        let less = described.drop_last();
        let last = described.last();
        let n = described.len() - 1;
        let before = spec_offered(less);
        lemma_offered(less);
        lemma_listed(described, before, last.command);
        lemma_push(before, n as usize);
        assert forall|i: int| 0 <= i < n implies #[trigger] described[i] == less[i] by {}
        assert forall|i: int| 0 <= i < n implies spec_is_offered(less, i) == spec_is_offered(
            described,
            i,
        ) by {}
        if last.joined && last.usable {
            if spec_listed(described, before, last.command) {
                let k = choose|k: int|
                    0 <= k < before.len() && described[(#[trigger] before[k]) as int].command.bot
                        == last.command.bot && described[before[k] as int].command.name
                        == last.command.name;
                assert(before.contains(before[k]));
            } else if !spec_is_offered(described, n) {
                let i = choose|i: int|
                    0 <= i < n && (#[trigger] described[i]).joined && described[i].usable
                        && described[i].command.bot == last.command.bot && described[i].command.name
                        == last.command.name;
                let first = lemma_first_offered(described, i);
                assert(before.contains(first as usize));
                let k = choose|k: int| 0 <= k < before.len() && before[k] == first as usize;
            }
        }
    }
}

/// Of a command that is usable and whose bot is in the room, one description is
/// offered, no later than any (BO-9).
proof fn lemma_first_offered(described: Seq<Described>, at: int) -> (first: int)
    requires
        0 <= at < described.len(),
        described[at].joined,
        described[at].usable,
    ensures
        0 <= first <= at,
        spec_is_offered(described, first),
        described[first].command.bot == described[at].command.bot,
        described[first].command.name == described[at].command.name,
    decreases at,
{
    if spec_is_offered(described, at) {
        at
    } else {
        let i = choose|i: int|
            0 <= i < at && (#[trigger] described[i]).joined && described[i].usable
                && described[i].command.bot == described[at].command.bot
                && described[i].command.name == described[at].command.name;
        lemma_first_offered(described, i)
    }
}

/// Whether one of the descriptions in the list is of the bot and the name of
/// `command` (BO-9).
fn listed(described: &[Described], list: &[usize], command: BotCommand) -> (r: bool)
    requires
        forall|k: int| 0 <= k < list@.len() ==> (#[trigger] list@[k]) < described@.len(),
    ensures
        r == spec_listed(described@, list@, command),
{
    let mut k: usize = 0;
    while k < list.len()
        invariant
            k <= list@.len(),
            forall|l: int| 0 <= l < list@.len() ==> (#[trigger] list@[l]) < described@.len(),
            forall|l: int|
                0 <= l < k ==> !(described@[(#[trigger] list@[l]) as int].command.bot == command.bot
                    && described@[list@[l] as int].command.name == command.name),
        decreases list@.len() - k,
    {
        let other = described[list[k]].command;
        if other.bot == command.bot && other.name == command.name {
            proof {
                lemma_listed(described@, list@, command);
            }
            return true;
        }
        k += 1;
    }
    proof {
        lemma_listed(described@, list@, command);
    }
    false
}

/// Whether the description at `at` is offered (BO-9).
fn is_offered(described: &[Described], at: usize) -> (r: bool)
    ensures
        r == spec_is_offered(described@, at as int),
{
    if at >= described.len() {
        return false;
    }
    let one = described[at];
    if !one.joined || !one.usable {
        return false;
    }
    let mut i: usize = 0;
    while i < at
        invariant
            i <= at < described@.len(),
            one == described@[at as int],
            forall|k: int|
                0 <= k < i && (#[trigger] described@[k]).joined && described@[k].usable
                    ==> described@[k].command.bot != one.command.bot || described@[k].command.name
                    != one.command.name,
        decreases at - i,
    {
        let other = described[i];
        if other.joined && other.usable && other.command.bot == one.command.bot
            && other.command.name == one.command.name {
            return false;
        }
        i += 1;
    }
    true
}

/// [`spec_first_meant`] with quantifiers (BO-10).
proof fn lemma_first_meant(
    described: Seq<Described>,
    places: Seq<usize>,
    asked: Asked,
    name: u64,
    from: int,
)
    requires
        0 <= from,
    ensures
        match spec_first_meant(described, places, asked, name, from) {
            Some(at) => exists|k: int|
                from <= k < places.len() && (#[trigger] places[k]) == at && spec_meant(
                    described[at].command,
                    asked,
                    name,
                ) && forall|l: int|
                    from <= l < k ==> !spec_meant(
                        described[(#[trigger] places[l]) as int].command,
                        asked,
                        name,
                    ),
            None => forall|k: int|
                from <= k < places.len() ==> !spec_meant(
                    described[(#[trigger] places[k]) as int].command,
                    asked,
                    name,
                ),
        },
    decreases places.len() - from,
{
    if from < places.len() {
        if !spec_meant(described[places[from] as int].command, asked, name) {
            lemma_first_meant(described, places, asked, name, from + 1);
        }
    }
}

/// [`spec_another_meant`] with a quantifier (BO-10 and BO-12).
proof fn lemma_another_meant(
    described: Seq<Described>,
    places: Seq<usize>,
    asked: Asked,
    name: u64,
    bot: u64,
    from: int,
)
    requires
        0 <= from,
    ensures
        spec_another_meant(described, places, asked, name, bot, from) <==> exists|k: int|
            from <= k < places.len() && spec_meant(
                described[(#[trigger] places[k]) as int].command,
                asked,
                name,
            ) && described[places[k] as int].command.bot != bot,
    decreases places.len() - from,
{
    if from < places.len() {
        lemma_another_meant(described, places, asked, name, bot, from + 1);
    }
}

/// Whether a command that is offered can be meant and is not `bot`'s (BO-10 and
/// BO-12).
spec fn spec_others(described: Seq<Described>, asked: Asked, name: u64, bot: u64) -> bool {
    exists|i: int| #[trigger]
        spec_is_meant(described, i, asked, name) && described[i].command.bot != bot
}

/// The walks over what is offered, by [`spec_is_meant`] (BO-10 and BO-12).
proof fn lemma_meant(described: Seq<Described>, asked: Asked, name: u64, bot: u64)
    requires
        described.len() <= usize::MAX,
    ensures
        match spec_first_meant(described, spec_offered(described), asked, name, 0) {
            Some(at) => spec_is_meant(described, at, asked, name) && forall|i: int| #[trigger]
                spec_is_meant(described, i, asked, name) ==> at <= i,
            None => forall|i: int| !#[trigger] spec_is_meant(described, i, asked, name),
        },
        spec_another_meant(described, spec_offered(described), asked, name, bot, 0)
            <==> spec_others(described, asked, name, bot),
{
    let places = spec_offered(described);
    lemma_offered(described);
    lemma_first_meant(described, places, asked, name, 0);
    lemma_another_meant(described, places, asked, name, bot, 0);
    assert forall|k: int| 0 <= k < places.len() implies spec_is_offered(
        described,
        (#[trigger] places[k]) as int,
    ) by {
        assert(places.contains(places[k]));
    }
    assert forall|i: int| #[trigger] spec_is_meant(described, i, asked, name) implies exists|k: int|

        0 <= k < places.len() && #[trigger] places[k] == i by {
        assert(places.contains(i as usize));
    }
    if spec_another_meant(described, places, asked, name, bot, 0) {
        let k = choose|k: int|
            0 <= k < places.len() && spec_meant(
                described[(#[trigger] places[k]) as int].command,
                asked,
                name,
            ) && described[places[k] as int].command.bot != bot;
        assert(spec_is_meant(described, places[k] as int, asked, name));
    }
}

/// One bot has one command of a name that is offered (BO-9 and BO-10).
proof fn lemma_one_meant(described: Seq<Described>, i: int, j: int, asked: Asked, name: u64)
    requires
        spec_is_meant(described, i, asked, name),
        spec_is_meant(described, j, asked, name),
        described[i].command.bot == described[j].command.bot,
    ensures
        i == j,
{
}

/// [`spec_resolve`] by [`spec_is_meant`] (BO-10).
proof fn lemma_resolve(own: bool, asked: Asked, name: u64, described: Seq<Described>)
    requires
        described.len() <= usize::MAX,
    ensures
        match spec_resolve(own, asked, name, described) {
            Resolved::Own => own && asked is Plain,
            Resolved::Unknown => !(own && asked is Plain) && forall|i: int|
                !#[trigger] spec_is_meant(described, i, asked, name),
            Resolved::Bot(at) => !(own && asked is Plain) && spec_is_meant(
                described,
                at as int,
                asked,
                name,
            ) && forall|i: int| #[trigger] spec_is_meant(described, i, asked, name) ==> i == at,
            Resolved::Ambiguous => !(own && asked is Plain) && !(asked is Bot) && exists|
                i: int,
                j: int,
            |
                0 <= i < j < described.len() && #[trigger] spec_is_meant(described, i, asked, name)
                    && #[trigger] spec_is_meant(described, j, asked, name),
        },
{
    if !(own && asked is Plain) {
        lemma_meant(described, asked, name, 0);
        if let Some(at) = spec_first_meant(described, spec_offered(described), asked, name, 0) {
            let bot = described[at].command.bot;
            lemma_meant(described, asked, name, bot);
            if !spec_others(described, asked, name, bot) {
                assert forall|i: int| #[trigger] spec_is_meant(described, i, asked, name) implies i
                    == at by {
                    lemma_one_meant(described, i, at, asked, name);
                }
            }
        }
    }
}

/// Whether what was typed fits a command (BO-10).
fn meant(command: BotCommand, asked: Asked, name: u64) -> (r: bool)
    ensures
        r == spec_meant(command, asked, name),
{
    command.name == name && match asked {
        Asked::Plain => true,
        Asked::Local(local) => command.local == local,
        Asked::Bot(bot) => command.bot == bot,
        Asked::Nobody => false,
    }
}

/// The first description that is offered and can be meant (BO-10). Only one
/// that could be meant is asked whether it is offered.
fn first_meant(described: &[Described], asked: Asked, name: u64) -> (r: Option<usize>)
    ensures
        match r {
            Some(at) => spec_is_meant(described@, at as int, asked, name) && forall|i: int|
             #[trigger]
                spec_is_meant(described@, i, asked, name) ==> at <= i,
            None => forall|i: int| !#[trigger] spec_is_meant(described@, i, asked, name),
        },
{
    let mut at: usize = 0;
    while at < described.len()
        invariant
            at <= described@.len(),
            forall|i: int| #[trigger] spec_is_meant(described@, i, asked, name) ==> at <= i,
        decreases described@.len() - at,
    {
        let one = described[at];
        if one.joined && one.usable && meant(one.command, asked, name) && is_offered(
            described,
            at,
        ) {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// Whether a command that is offered can be meant and is not `bot`'s (BO-10 and
/// BO-12). Only one that could be is asked whether it is offered.
fn others(described: &[Described], asked: Asked, name: u64, bot: u64) -> (r: bool)
    ensures
        r == spec_others(described@, asked, name, bot),
{
    let mut at: usize = 0;
    while at < described.len()
        invariant
            at <= described@.len(),
            forall|i: int| #[trigger]
                spec_is_meant(described@, i, asked, name) && described@[i].command.bot != bot ==> at
                    <= i,
        decreases described@.len() - at,
    {
        let one = described[at];
        if one.joined && one.usable && one.command.bot != bot && meant(one.command, asked, name)
            && is_offered(described, at) {
            assert(spec_is_meant(described@, at as int, asked, name));
            return true;
        }
        at += 1;
    }
    false
}

/// Whether a byte may stand in a key (BO-13).
spec fn spec_key_byte(byte: u8) -> bool {
    b'a' <= byte <= b'z' || b'A' <= byte <= b'Z' || b'0' <= byte <= b'9' || byte == b'-'
}

/// [`spec_key_from`] with a quantifier (BO-13).
proof fn lemma_key_from(key: Seq<u8>, at: int)
    requires
        0 <= at,
    ensures
        spec_key_from(key, at) <==> forall|i: int|
            at <= i < key.len() ==> spec_key_byte(#[trigger] key[i]),
    decreases key.len() - at,
{
    if at < key.len() {
        lemma_key_from(key, at + 1);
    }
}

/// What a name may hold at `at` (BO-13).
spec fn spec_name_byte(name: Seq<u8>, at: int) -> bool {
    name[at] != b'@' && !spec_space(name[at]) && spec_wide(name, at) == 0 && !spec_hides(name, at)
        && 0x20u8 <= name[at] && name[at] != 0x7fu8
}

/// [`spec_name_from`] with a quantifier (BO-13).
proof fn lemma_name_from(name: Seq<u8>, at: int)
    requires
        0 <= at,
    ensures
        spec_name_from(name, at) <==> forall|i: int|
            at <= i < name.len() ==> #[trigger] spec_name_byte(name, i),
    decreases name.len() - at,
{
    if at < name.len() {
        let here = spec_name_byte(name, at);
        lemma_name_from(name, at + 1);
    }
}

/// What a name may hold, by the bytes and by the character's number (BO-13).
proof fn lemma_name_byte(name: Seq<u8>, at: int)
    requires
        0 <= at < name.len(),
    ensures
        spec_name_byte(name, at) <==> name[at] != 0x40 && (spec_character(name, at) matches Some(
            character,
        ) ==> !spec_not_in_a_name(character)),
{
}

/// Whether a character starts at `at` that is not seen or that turns the
/// direction of the text about it (BO-13).
fn hides(name: &[u8], at: usize) -> (r: bool)
    requires
        at < name@.len(),
    ensures
        r == spec_hides(name@, at as int),
{
    let left = name.len() - at;
    let first = name[at];
    if left < 2 {
        return false;
    }
    let second = name[at + 1];
    if first == 0xc2 && (0x80 <= second && second <= 0x9f || second == 0xad) || first == 0xd8
        && second == 0x9c {
        return true;
    }
    if left < 3 {
        return false;
    }
    let third = name[at + 2];
    if first == 0xe1 && second == 0xa0 && third == 0x8e || first == 0xe2 && second == 0x80 && (0x8b
        <= third && third <= 0x8f || 0xa8 <= third && third <= 0xae) || first == 0xe2 && second
        == 0x81 && 0xa0 <= third && third <= 0xaf || first == 0xef && second == 0xb8 && 0x80
        <= third && third <= 0x8f || first == 0xef && second == 0xbb && third == 0xbf {
        return true;
    }
    left > 3 && first == 0xf3 && second == 0xa0 && 0x80 <= third && third <= 0xbf && 0x80 <= name[at
        + 3] && name[at + 3] <= 0xbf
}

/// Words that stand at characters, and more of them, stand at characters
/// (BO-1).
proof fn lemma_uncut(text: Seq<u8>, mentions: Seq<Mention>, at: int, words: Seq<Span>)
    requires
        0 <= at <= text.len() <= usize::MAX,
        spec_boundary(text, at),
        forall|i: int|
            0 <= i < text.len() && (#[trigger] text[i]) < 0x80u8 ==> spec_boundary(text, i + 1),
        forall|i: int|
            0 <= i < words.len() ==> spec_boundary(text, (#[trigger] words[i]).start as int)
                && spec_boundary(text, words[i].end as int),
    ensures
        match spec_words_on(text, mentions, at, words) {
            Ok(words) => forall|i: int|
                0 <= i < words.len() ==> spec_boundary(text, (#[trigger] words[i]).start as int)
                    && spec_boundary(text, words[i].end as int),
            Err(BrokenWords::Malformed) => true,
            Err(BrokenWords::Unclosed { start, .. }) => spec_boundary(text, start as int),
            Err(BrokenWords::Behind { start, at, .. }) => spec_boundary(text, start as int)
                && spec_boundary(text, at as int),
        },
    decreases text.len() - at,
{
    let start = spec_word_start(text, mentions, at);
    lemma_word_start(text, mentions, at);
    if start < text.len() {
        if start > at {
            assert(spec_break(text, mentions, start - 1));
        }
        if spec_quoted(text, mentions, start) {
            lemma_close(text, mentions, text[start], start + 1);
        } else {
            lemma_word_end(text, mentions, start);
        }
        if let WordReach::At(end) = spec_word_reach(text, mentions, start) {
            if start < end <= text.len() {
                lemma_uncut(text, mentions, end, words.push(spec_span(mentions, start, end)));
            }
        }
    }
}

/// How a number is written, by its digits (BO-6).
proof fn lemma_written(number: nat)
    ensures
        spec_digits(spec_written(number)),
        spec_amount(spec_written(number)) == number,
    decreases number,
{
    reveal_with_fuel(spec_amount, 2);
    if number >= 10 {
        lemma_written(number / 10);
        lemma_amount_push(spec_written(number / 10), (0x30 + number % 10) as u8);
    }
}

/// A key's bytes are what a long name of component 114 may hold (BO-13).
proof fn lemma_typable_from(key: Seq<u8>, at: int)
    requires
        0 <= at,
        forall|i: int| 0 <= i < key.len() ==> spec_key_byte(#[trigger] key[i]),
    ensures
        spec_typable_from(key, at),
    decreases key.len() - at,
{
    if at < key.len() {
        lemma_typable_from(key, at + 1);
    }
}

/// What each form of a command that is offered comes to (BO-12).
proof fn lemma_forms(own: bool, at: int, described: Seq<Described>)
    requires
        described.len() <= usize::MAX,
        spec_is_offered(described, at),
    ensures
        ({
            let command = described[at].command;
            let others = |asked: Asked| spec_others(described, asked, command.name, command.bot);
            let means = |form: Written|
                spec_resolve(own, spec_asked(form, command), command.name, described)
                    == Resolved::Bot(at as usize);
            &&& spec_form(own, at, described) == if !own && !others(Asked::Plain) {
                Some(Written::Name)
            } else if !others(Asked::Local(command.local)) {
                Some(Written::Local)
            } else {
                Some(Written::Whole)
            }
            &&& means(Written::Name) == (!own && !others(Asked::Plain))
            &&& means(Written::Local) == !others(Asked::Local(command.local))
            &&& means(Written::Whole)
        }),
{
    let command = described[at].command;
    assert forall|form: Written|
        #![trigger spec_asked(form, command)]
        {
            let asked = spec_asked(form, command);
            &&& spec_is_meant(described, at, asked, command.name)
            &&& spec_another_meant(
                described,
                spec_offered(described),
                asked,
                command.name,
                command.bot,
                0,
            ) == spec_others(described, asked, command.name, command.bot)
            &&& (spec_resolve(own, asked, command.name, described) == Resolved::Bot(at as usize))
                == (!(own && form is Name) && !spec_others(
                described,
                asked,
                command.name,
                command.bot,
            ))
        } by {
        let asked = spec_asked(form, command);
        lemma_meant(described, asked, command.name, command.bot);
        lemma_resolve(own, asked, command.name, described);
        assert(spec_is_meant(described, at, asked, command.name));
        if !spec_others(described, asked, command.name, command.bot) {
            assert forall|i: int| #[trigger]
                spec_is_meant(described, i, asked, command.name) implies i == at by {
                lemma_one_meant(described, i, at, asked, command.name);
            }
        }
    }
    assert(spec_asked(Written::Name, command) is Plain);
    assert(spec_asked(Written::Local, command) == Asked::Local(command.local));
    assert(spec_asked(Written::Whole, command) == Asked::Bot(command.bot));
    lemma_meant(described, Asked::Bot(command.bot), command.name, command.bot);
}

/// Gives the words of the rest of the draft, from `from` on, which is the
/// `rest` of [`Reading`](crate::command::Reading). `text` is the whole draft
/// and `mentions` its mention list. [`unquote`](crate::command::unquote) gives
/// what a word stands for.
///
/// - BO-1: words are parted by the white space of CL-1 and quoted by CL-5's
///   rules, for every word. A mention is never parted, a mark in a word is an
///   ordinary character, and a word that starts with a dash is a word.
/// - BO-2: a quotation without an end, and one with something right behind it,
///   are refused, the first from the left, and so are an offset past the
///   draft's end and mentions that are not the draft's.
/// - BO-11: no precondition and no panic.
///
/// # Errors
///
/// The first of the [`BrokenWords`] from the left.
pub fn value_words(text: &[u8], mentions: &[Mention], from: usize) -> (r: Result<
    Vec<Span>,
    BrokenWords,
>)
    ensures
        r matches Ok(words) ==> spec_value_words(text@, mentions@, from as int) == Ok::<
            Seq<Span>,
            BrokenWords,
        >(words@),
        r matches Err(broken) ==> spec_value_words(text@, mentions@, from as int) == Err::<
            Seq<Span>,
            BrokenWords,
        >(broken),
        // BO-1. In plain terms: what is a word and what stands between.
        r matches Ok(words) ==> spec_parted(text@, mentions@, from as int, words@),
        // BO-2. In plain terms: which inputs are nobody's draft.
        r == Err::<Vec<Span>, BrokenWords>(BrokenWords::Malformed) <==> from > text@.len() || (
        exists|i: int|
            0 <= i < mentions@.len() && ((#[trigger] mentions@[i]).start >= mentions@[i].end
                || mentions@[i].end > text@.len())) || (exists|i: int, j: int|
            0 <= i < j < mentions@.len() && (#[trigger] mentions@[i]).end > (
            #[trigger] mentions@[j]).start),
        // BO-2. In plain terms: where a broken quotation stands.
        r matches Err(BrokenWords::Unclosed { before, start }) ==> from <= start < text@.len() && (
        text@[start as int] == b'"' || text@[start as int] == b'\'') && 2 * before <= start - from,
        r matches Err(BrokenWords::Behind { before, start, at }) ==> from <= start && start + 1 < at
            < text@.len() && text@[at - 1] == text@[start as int] && (text@[start as int] == b'"'
            || text@[start as int] == b'\'') && !spec_gap(text@, mentions@, at as int) && 2 * before
            <= start - from,
{
    if from > text.len() || !mentions_ok(text.len(), mentions) {
        proof {
            lemma_fits(text@.len() as int, mentions@);
        }
        return Err(BrokenWords::Malformed);
    }
    proof {
        lemma_fits(text@.len() as int, mentions@);
    }
    let mut words: Vec<Span> = Vec::new();
    let mut place: usize = 0;
    let mut at = from;
    while at < text.len()
        invariant
            from <= at <= text@.len(),
            spec_fits(text@.len() as int, mentions@),
            spec_apart(mentions@),
            spec_passed(mentions@, place as int, at as int),
            spec_words_on(text@, mentions@, from as int, Seq::empty()) == spec_words_on(
                text@,
                mentions@,
                at as int,
                words@,
            ),
            spec_parted_to(text@, mentions@, from as int, at as int, words@),
            words@.len() > 0 ==> words@.last().end == at && (at == text@.len() || spec_break(
                text@,
                mentions@,
                at as int,
            )),
            words@.len() > 0 ==> 2 * words@.len() - 1 <= at - from,
        decreases text@.len() - at,
    {
        let start = word_start(text, mentions, &mut place, at);
        proof {
            lemma_word_start(text@, mentions@, at as int);
            lemma_parted_gap(text@, mentions@, from as int, at as int, start as int, words@);
        }
        if start >= text.len() {
            return Ok(words);
        }
        let ahead = place;
        let end = if quoted(text, mentions, &mut place, start) {
            let mark = text[start];
            let Some(last) = close(text, mentions, &mut place, mark, start + 1) else {
                return Err(BrokenWords::Unclosed { before: words.len(), start });
            };
            let end = last + 1;
            proof {
                lemma_close(text@, mentions@, mark, start as int + 1);
                lemma_covered(mentions@, start as int);
            }
            if end < text.len() && !parts(text, mentions, &mut place, end) {
                proof {
                    lemma_gap(text@, mentions@, end as int);
                }
                return Err(BrokenWords::Behind { before: words.len(), start, at: end });
            }
            end
        } else {
            proof {
                lemma_word_end(text@, mentions@, start as int);
            }
            word_end(text, mentions, &mut place, start)
        };
        let word = span(mentions, ahead, start, end);
        proof {
            lemma_parted_word(text@, mentions@, from as int, start as int, words@, word);
        }
        words.push(word);
        at = end;
    }
    Ok(words)
}

/// Shares `words` words out among the required `parameters`, which stand in the
/// order the bot gives them.
///
/// - BO-3: each gets one word or more, in order, and all are given out. What is
///   left over goes to the first array, or else to a free string that is last.
/// - BO-4: too few and too many are refused.
/// - BO-11: no precondition and no panic.
///
/// # Errors
///
/// The first parameter without a word, or the first word without a parameter.
pub fn share(words: usize, parameters: &[Fill]) -> (r: Result<Vec<Share>, Misfit>)
    ensures
        r matches Ok(shares) ==> spec_share(words as int, parameters@) == Ok::<Seq<Share>, Misfit>(
            shares@,
        ),
        r matches Err(misfit) ==> spec_share(words as int, parameters@) == Err::<
            Seq<Share>,
            Misfit,
        >(misfit),
        // BO-3. In plain terms.
        r matches Ok(shares) ==> spec_dealt(words as int, parameters@, shares@),
        // BO-4. In plain terms.
        (r matches Err(misfit) && misfit is Missing) <==> words < parameters@.len(),
        (r matches Err(misfit) && misfit is TooMany) <==> words > parameters@.len() && (
        parameters@.len() == 0 || !(parameters@.last() is Text)) && forall|i: int|
            0 <= i < parameters@.len() ==> !(#[trigger] parameters@[i] is Many),
        r matches Err(Misfit::Missing { parameter }) ==> parameter == words,
        r matches Err(Misfit::TooMany { word }) ==> word == parameters@.len(),
{
    let count = parameters.len();
    proof {
        lemma_first_many(parameters@, 0);
    }
    if words < count {
        return Err(Misfit::Missing { parameter: words });
    }
    let over = words - count;
    let taker = if over == 0 {
        count
    } else {
        match taker(parameters) {
            Some(taker) => taker,
            None => return Err(Misfit::TooMany { word: count }),
        }
    };
    let mut shares: Vec<Share> = Vec::new();
    let mut at: usize = 0;
    while at < count
        invariant
            at <= count == parameters@.len(),
            count + over == words,
            shares@.len() == at,
            forall|i: int|
                0 <= i < at ==> #[trigger] shares@[i] == spec_part(taker as int, over as int, i),
        decreases count - at,
    {
        let from = if at <= taker {
            at
        } else {
            at + over
        };
        let to = if at < taker {
            at + 1
        } else {
            at + over + 1
        };
        shares.push(Share { from, to });
        at += 1;
    }
    proof {
        assert(shares@ =~= Seq::new(
            parameters@.len(),
            |i: int| spec_part(taker as int, over as int, i),
        ));
    }
    Ok(shares)
}

/// Says which required parameters the word `word` of `words` may be for, both
/// counted from 0. `words` is the number of all the words there are, also those
/// behind the word, and of one more where a new word would start at the caret.
///
/// BO-5: `last` is the parameter [`share`] gives the word to; and where the
/// words do not go round, the one it has if each takes one, or none for a word
/// too many. `first` is the earliest that `share` gives it to with these words
/// and any number more. BO-11: no precondition and no panic.
pub fn parameter_at(word: usize, words: usize, parameters: &[Fill]) -> (r: Option<Reach>)
    ensures
        r == spec_reach(word as int, words as int, parameters@),
        // BO-5. In plain terms.
        word >= words ==> r is None,
        r matches Some(reach) ==> reach.first <= reach.last < parameters@.len() && reach.last
            <= word,
        word < words <= parameters@.len() ==> (r matches Some(reach) && reach.last == word),
        // BO-5. In plain terms, for the word that is being typed: once every
        // parameter has a word, it is the last one's, or one too many.
        words > parameters@.len() && word == words - 1 ==> if parameters@.len() > 0 && (
        parameters@.last() is Text || exists|i: int|
            0 <= i < parameters@.len() && #[trigger] parameters@[i] is Many) {
            r matches Some(reach) && reach.last == parameters@.len() - 1
        } else {
            r is None
        },
        // BO-5. In plain terms, for more words: only an array at or before the
        // word's parameter takes the word away from it, and the first does.
        r matches Some(reach) ==> forall|i: int|
            0 <= i < reach.first ==> !(#[trigger] parameters@[i] is Many),
        r matches Some(reach) ==> parameters@[reach.first as int] is Many || reach.first
            == reach.last,
{
    if word >= words {
        return None;
    }
    let count = parameters.len();
    proof {
        lemma_first_many(parameters@, 0);
    }
    let last = if words <= count {
        word
    } else {
        let over = words - count;
        match taker(parameters) {
            Some(taker) => if word < taker {
                word
            } else if word - taker <= over {
                taker
            } else {
                word - over
            },
            None => if word < count {
                word
            } else {
                return None;
            },
        }
    };
    let first = match first_many(parameters) {
        Some(many) => if many <= last {
            many
        } else {
            last
        },
        None => last,
    };
    Some(Reach { first, last })
}

/// Reads a whole number.
///
/// BO-6: a `-` or none, and then digits of ASCII and nothing else, no further
/// from zero than [`LARGEST_WHOLE`]. Zeros in front change nothing, and `-0` is
/// 0. BO-11: no precondition and no panic.
pub fn whole_number(bytes: &[u8]) -> (r: Option<i64>)
    ensures
        match r {
            Some(number) => spec_whole_number(bytes@) == Some(number as int),
            None => spec_whole_number(bytes@) is None,
        },
        // BO-6. In plain terms: the ends, and what a number is written with.
        r matches Some(number) ==> -9_007_199_254_740_991 <= number <= 9_007_199_254_740_991,
        r is Some ==> bytes@.len() > 0 && bytes@.last() != b'-' && forall|i: int|
            0 <= i < bytes@.len() ==> 0x30 <= #[trigger] bytes@[i] <= 0x39 || i == 0 && bytes@[i]
                == 0x2d,
        bytes@.len() == 1 && 0x30 <= bytes@[0] <= 0x39 ==> r == Some((bytes@[0] - 0x30) as i64),
{
    let minus = !bytes.is_empty() && bytes[0] == b'-';
    let amount = if minus {
        amount(bytes, 1)
    } else {
        amount(bytes, 0)
    };
    proof {
        let from: int = if minus {
            1
        } else {
            0
        };
        let digits = bytes@.skip(from);
        if !minus {
            assert(digits =~= bytes@);
        }
        if amount is Some {
            assert forall|i: int| 0 <= i < bytes@.len() implies 0x30 <= #[trigger] bytes@[i] <= 0x39
                || i == 0 && bytes@[i] == 0x2d by {
                if i >= from {
                    assert(digits[i - from] == bytes@[i]);
                }
            }
        }
        if bytes@.len() == 1 {
            reveal_with_fuel(spec_amount, 2);
        }
    }
    match amount {
        Some(amount) => if minus {
            Some(-amount)
        } else {
            Some(amount)
        },
        None => None,
    }
}

/// Reads a boolean, by the text a word stands for.
///
/// BO-15: `true` and `yes`, `false` and `no`, with the letters of ASCII in any
/// case, and nothing else. BO-11: no precondition and no panic.
pub fn truth(word: &[u8]) -> (r: Option<bool>)
    ensures
        r == spec_truth(word@),
        // BO-15. In plain terms, by the letters: `true` or `yes`.
        r == Some(true) <==> {
            ||| word@.len() == 4 && spec_either(word@[0], 0x54, 0x74) && spec_either(
                word@[1],
                0x52,
                0x72,
            ) && spec_either(word@[2], 0x55, 0x75) && spec_either(word@[3], 0x45, 0x65)
            ||| word@.len() == 3 && spec_either(word@[0], 0x59, 0x79) && spec_either(
                word@[1],
                0x45,
                0x65,
            ) && spec_either(word@[2], 0x53, 0x73)
        },
        // `false` or `no`.
        r == Some(false) <==> {
            ||| word@.len() == 5 && spec_either(word@[0], 0x46, 0x66) && spec_either(
                word@[1],
                0x41,
                0x61,
            ) && spec_either(word@[2], 0x4c, 0x6c) && spec_either(word@[3], 0x53, 0x73)
                && spec_either(word@[4], 0x45, 0x65)
            ||| word@.len() == 2 && spec_either(word@[0], 0x4e, 0x6e) && spec_either(
                word@[1],
                0x4f,
                0x6f,
            )
        },
{
    proof {
        reveal_with_fuel(spec_says, 6);
    }
    let len = word.len();
    if len == 4 && is_letter(word[0], b't') && is_letter(word[1], b'r') && is_letter(word[2], b'u')
        && is_letter(word[3], b'e') || len == 3 && is_letter(word[0], b'y') && is_letter(
        word[1],
        b'e',
    ) && is_letter(word[2], b's') {
        Some(true)
    } else if len == 5 && is_letter(word[0], b'f') && is_letter(word[1], b'a') && is_letter(
        word[2],
        b'l',
    ) && is_letter(word[3], b's') && is_letter(word[4], b'e') || len == 2 && is_letter(
        word[0],
        b'n',
    ) && is_letter(word[1], b'o') {
        Some(false)
    } else {
        None
    }
}

/// Says which variant of a parameter's type a word is, by its place in `kinds`.
///
/// BO-7: the literal it equals; else, for a word in quotation marks, text; else
/// a whole number, a boolean, a user, a room alias, a room, an event, a server
/// name, and text, the first of these that the word can be read as and the type
/// has. Of two alike the first listed counts. What a mention says is no
/// literal, number, boolean or server name; a word in quotation marks is a
/// literal only of text; and a word with a part of a mention, or with something
/// beside one, is text or nothing. BO-11: no precondition and no panic.
pub fn fit(kinds: &[Kind], word: WordFacts) -> (r: Option<usize>)
    ensures
        match r {
            Some(at) => spec_fit(kinds@, word) == Some(at as int),
            None => spec_fit(kinds@, word) is None,
        },
        // BO-7. With quantifiers.
        r is None <==> forall|i: int|
            0 <= i < kinds@.len() ==> !spec_reads(#[trigger] kinds@[i], word),
        r matches Some(at) ==> at < kinds@.len() && spec_reads(kinds@[at as int], word) && forall|
            i: int,
        |
            0 <= i < kinds@.len() && spec_reads(#[trigger] kinds@[i], word) ==> spec_order(
                kinds@[at as int],
                word.quoted,
            ) < spec_order(kinds@[i], word.quoted) || spec_order(kinds@[i], word.quoted)
                == spec_order(kinds@[at as int], word.quoted) && at <= i,
        // BO-7. In plain terms: a literal, quotation marks, a mention and a word
        // that a mention is a part of.
        !word.mentioned && !word.mixed && kinds@.contains(Kind::Literal { equal: true, text: true })
            ==> (r matches Some(at) && kinds@[at as int] is Literal),
        !word.mentioned && !word.mixed && !word.quoted && kinds@.contains(
            Kind::Literal { equal: true, text: false },
        ) ==> (r matches Some(at) && kinds@[at as int] is Literal),
        r matches Some(at) ==> !(kinds@[at as int] matches Kind::Literal { equal: false, .. }),
        word.quoted && !kinds@.contains(Kind::Literal { equal: true, text: true })
            && kinds@.contains(Kind::Text) ==> (r matches Some(at) && kinds@[at as int] is Text),
        word.quoted ==> (r matches Some(at) ==> !(kinds@[at as int] matches Kind::Literal {
            text: false,
            ..
        })),
        word.mixed ==> (r matches Some(at) ==> kinds@[at as int] is Text),
        word.mentioned ==> (r matches Some(at) ==> !(kinds@[at as int] is Literal
            || kinds@[at as int] is Integer || kinds@[at as int] is Boolean
            || kinds@[at as int] is ServerName)),
{
    let mut best: Option<usize> = None;
    let mut i: usize = 0;
    while i < kinds.len()
        invariant
            i <= kinds@.len(),
            match best {
                Some(at) => at < i && spec_fit(kinds@.take(i as int), word) == Some(at as int),
                None => spec_fit(kinds@.take(i as int), word) is None,
            },
        decreases kinds@.len() - i,
    {
        proof {
            assert(kinds@.take(i + 1).drop_last() =~= kinds@.take(i as int));
        }
        if reads(kinds[i], word) {
            let better = match best {
                None => true,
                Some(at) => order(kinds[i], word.quoted) < order(kinds[at], word.quoted),
            };
            if better {
                best = Some(i);
            }
        }
        i += 1;
    }
    proof {
        assert(kinds@.take(i as int) =~= kinds@);
        lemma_fit(kinds@, word);
    }
    best
}

/// Says whether a command may be shown, and gives the places of the parameters
/// that Kyubi fills, in their order.
///
/// BO-8: none where two parameters have one key, where a required one has a type
/// Kyubi does not know, or where a default is not of its parameter's type. An
/// optional parameter of a type Kyubi does not know, or with a key that cannot
/// be typed, is left out. BO-11: no precondition and no panic.
pub fn kept(parameters: &[ParameterFacts]) -> (r: Option<Vec<usize>>)
    ensures
        match r {
            Some(list) => spec_kept(parameters@) == Some(list@),
            None => spec_kept(parameters@) is None,
        },
        // BO-8. In plain terms: when the command is hidden.
        r is None <==> {
            ||| exists|i: int, j: int|
                0 <= i < j < parameters@.len() && (#[trigger] parameters@[i]).key == (
                #[trigger] parameters@[j]).key
            ||| exists|i: int|
                0 <= i < parameters@.len() && !(#[trigger] parameters@[i]).readable
                    && !parameters@[i].optional
            ||| exists|i: int|
                0 <= i < parameters@.len() && (#[trigger] parameters@[i]).readable
                    && !parameters@[i].default_fits
        },
        // BO-8. In plain terms: which parameters are kept.
        r matches Some(list) ==> spec_rising(list@) && forall|i: usize| #[trigger]
            list@.contains(i) <==> i < parameters@.len() && parameters@[i as int].readable && (
            parameters@[i as int].typable || !parameters@[i as int].optional),
{
    proof {
        lemma_kept(parameters@);
    }
    let mut list: Vec<usize> = Vec::new();
    let mut i: usize = 0;
    while i < parameters.len()
        invariant
            i <= parameters@.len(),
            spec_kept(parameters@.take(i as int)) == Some(list@),
            spec_kept(parameters@) is None <==> spec_hidden(parameters@),
        decreases parameters@.len() - i,
    {
        let one = parameters[i];
        proof {
            assert(parameters@.take(i + 1).drop_last() =~= parameters@.take(i as int));
        }
        if has_key(parameters, i, one.key) {
            proof {
                let before = parameters@.take(i as int);
                lemma_has_key(before, one.key);
            }
            return None;
        }
        let hides = if one.readable {
            !one.default_fits
        } else {
            !one.optional
        };
        if hides {
            return None;
        }
        if one.readable && (one.typable || !one.optional) {
            list.push(i);
        }
        i += 1;
    }
    proof {
        assert(parameters@.take(i as int) =~= parameters@);
    }
    Some(list)
}

/// Gives the places of the descriptions that are offered, in their order.
///
/// BO-9: each command of a bot that is in the room, if it is usable, by its
/// first such description. Two are of one command if the bots and the names are
/// the same. BO-11: no precondition and no panic.
pub fn offered(described: &[Described]) -> (list: Vec<usize>)
    ensures
        list@ == spec_offered(described@),
        // BO-9. In plain terms.
        spec_rising(list@),
        forall|i: usize| #[trigger] list@.contains(i) <==> spec_is_offered(described@, i as int),
{
    let mut list: Vec<usize> = Vec::new();
    let mut i: usize = 0;
    while i < described.len()
        invariant
            i <= described@.len(),
            list@ == spec_offered(described@.take(i as int)),
        decreases described@.len() - i,
    {
        let one = described[i];
        let ghost before = described@.take(i as int);
        let ghost next = described@.take(i + 1);
        proof {
            assert(next.drop_last() =~= before);
            lemma_offered(before);
            assert forall|k: int| 0 <= k < list@.len() implies (#[trigger] list@[k]) < i by {
                assert(list@.contains(list@[k]));
            }
            lemma_listed(next, list@, one.command);
            lemma_listed(described@, list@, one.command);
            assert forall|k: int| 0 <= k < list@.len() implies next[(#[trigger] list@[k]) as int]
                == described@[list@[k] as int] by {}
            assert(spec_listed(next, list@, one.command) == spec_listed(
                described@,
                list@,
                one.command,
            ));
        }
        if one.joined && one.usable && !listed(described, &list, one.command) {
            list.push(i);
        }
        i += 1;
    }
    proof {
        assert(described@.take(i as int) =~= described@);
        lemma_offered(described@);
    }
    list
}

/// Says which command a name means. `own` is whether Kyubi or one of its
/// modules has a command of that name with its letters of ASCII in lower case,
/// whether it can be used here or not. `asked` is the bot named behind it, and
/// `described` what [`offered`] takes, whole: the answer is a place in it,
/// always of a command that is offered.
///
/// BO-10: without a bot, Kyubi's own command wherever there is one. Else the
/// command of that name of the bot named, of a bot with that localpart, or of
/// any bot, and with two bots that have one nothing is guessed. What is not
/// offered is never meant and stands in nobody's way. BO-11: no precondition
/// and no panic.
pub fn resolve(own: bool, asked: Asked, name: u64, described: &[Described]) -> (r: Resolved)
    ensures
        r == spec_resolve(own, asked, name, described@),
        // BO-10. In plain terms, one clause for each answer.
        r is Own <==> own && asked is Plain,
        r is Ambiguous <==> !(own && asked is Plain) && exists|i: int, j: int|
            0 <= i < j < described@.len() && #[trigger] spec_is_meant(described@, i, asked, name)
                && #[trigger] spec_is_meant(described@, j, asked, name),
        r is Unknown <==> !(own && asked is Plain) && forall|i: int|
            0 <= i < described@.len() ==> !#[trigger] spec_is_meant(described@, i, asked, name),
        r matches Resolved::Bot(at) ==> spec_is_meant(described@, at as int, asked, name) && forall|
            i: int,
        | #[trigger]
            spec_is_meant(described@, i, asked, name) ==> i == at,
        // BO-10. In plain terms: what is answered is offered, and is the bot's
        // that was named; and a bot that nobody knows has no command.
        r matches Resolved::Bot(at) ==> spec_is_offered(described@, at as int)
            && described@[at as int].command.name == name,
        r matches Resolved::Bot(at) ==> (asked matches Asked::Local(local)
            ==> described@[at as int].command.local == local),
        r matches Resolved::Bot(at) ==> (asked matches Asked::Bot(bot)
            ==> described@[at as int].command.bot == bot),
        asked is Nobody ==> r is Unknown,
        asked is Bot ==> !(r is Ambiguous),
{
    proof {
        assert(described@.len() == described.len());
        lemma_resolve(own, asked, name, described@);
        lemma_meant(described@, asked, name, 0);
    }
    if own && matches!(asked, Asked::Plain) {
        return Resolved::Own;
    }
    match first_meant(described, asked, name) {
        None => Resolved::Unknown,
        Some(at) => {
            let bot = described[at].command.bot;
            proof {
                lemma_meant(described@, asked, name, bot);
            }
            if others(described, asked, name, bot) {
                Resolved::Ambiguous
            } else {
                Resolved::Bot(at)
            }
        },
    }
}

/// Says how the menu writes the command described at `at`, where it is offered.
/// `own` is whether Kyubi or one of its modules has a command of its name, and
/// `described` what [`offered`] takes.
///
/// BO-12: the shortest form that [`resolve`] reads as this command, and none
/// where it is not offered. BO-11: no precondition and no panic.
pub fn written(own: bool, at: usize, described: &[Described]) -> (r: Option<Written>)
    ensures
        r == spec_form(own, at as int, described@),
        // BO-12. By what is offered, and by what the form means.
        r is None <==> !spec_is_offered(described@, at as int),
        r matches Some(form) ==> {
            let command = described@[at as int].command;
            let means = |form: Written|
                spec_resolve(own, spec_asked(form, command), command.name, described@);
            &&& means(form) == Resolved::Bot(at)
            &&& !(form is Name) ==> means(Written::Name) != Resolved::Bot(at)
            &&& form is Whole ==> means(Written::Local) != Resolved::Bot(at)
        },
{
    if !is_offered(described, at) {
        proof {
            if at < described@.len() {
                assert(described@.len() == described.len());
                let command = described@[at as int].command;
                lemma_meant(described@, Asked::Bot(command.bot), command.name, command.bot);
            }
        }
        return None;
    }
    let command = described[at].command;
    proof {
        lemma_forms(own, at as int, described@);
    }
    if !own && !others(described, Asked::Plain, command.name, command.bot) {
        Some(Written::Name)
    } else if !others(described, Asked::Local(command.local), command.name, command.bot) {
        Some(Written::Local)
    } else {
        Some(Written::Whole)
    }
}

/// Says whether a parameter's key, as it is typed, can be a flag.
///
/// BO-13: letters, digits and `-` of ASCII, at least one, and no `-` in front,
/// which is what component 114 asks of a long name. BO-11: no precondition and
/// no panic.
pub fn key_typable(key: &[u8]) -> (r: bool)
    ensures
        r == spec_key_typable(key@),
        // BO-13. In plain terms, by the bytes of ASCII.
        r <==> key@.len() > 0 && key@[0] != 0x2d && forall|i: int|
            0 <= i < key@.len() ==> 0x30 <= #[trigger] key@[i] <= 0x39 || 0x41 <= key@[i] <= 0x5a
                || 0x61 <= key@[i] <= 0x7a || key@[i] == 0x2d,
{
    proof {
        lemma_key_from(key@, 0);
    }
    if key.is_empty() || key[0] == b'-' {
        return false;
    }
    let mut i: usize = 0;
    while i < key.len()
        invariant
            i <= key@.len(),
            forall|k: int| 0 <= k < i ==> spec_key_byte(#[trigger] key@[k]),
        decreases key@.len() - i,
    {
        let byte = key[i];
        if !(b'a' <= byte && byte <= b'z' || b'A' <= byte && byte <= b'Z' || b'0' <= byte && byte
            <= b'9' || byte == b'-') {
            proof {
                lemma_key_from(key@, 0);
            }
            return false;
        }
        i += 1;
    }
    true
}

/// Says whether a command's name, as it is typed, can stand behind a `/`, and a
/// bot's localpart behind the `@` after it.
///
/// BO-13: it is not empty, does not start with `/`, and holds no `@`, no white
/// space, also none that parts no words, no control, and none of the characters
/// that are not seen or that turn the direction of text. Letters of every script
/// may stand in it, also ones that look like others. BO-11: no precondition and
/// no panic.
pub fn name_typable(name: &[u8]) -> (r: bool)
    ensures
        r == spec_name_typable(name@),
        // BO-13. In plain terms, by the numbers of the characters.
        r <==> name@.len() > 0 && name@[0] != 0x2f && forall|i: int|
            0 <= i < name@.len() ==> (#[trigger] name@[i]) != 0x40 && (spec_character(
                name@,
                i,
            ) matches Some(character) ==> !spec_not_in_a_name(character)),
{
    proof {
        lemma_name_from(name@, 0);
        assert forall|i: int| 0 <= i < name@.len() implies (#[trigger] spec_name_byte(name@, i)
            <==> name@[i] != 0x40 && (spec_character(name@, i) matches Some(character)
            ==> !spec_not_in_a_name(character))) by {
            lemma_name_byte(name@, i);
        }
    }
    if name.is_empty() || name[0] == b'/' {
        return false;
    }
    let mut i: usize = 0;
    while i < name.len()
        invariant
            i <= name@.len(),
            forall|k: int| 0 <= k < i ==> #[trigger] spec_name_byte(name@, k),
        decreases name@.len() - i,
    {
        let byte = name[i];
        if byte == b'@' || space(byte) || byte < 0x20 || byte == 0x7f || wide(name, i) != 0
            || hides(name, i) {
            proof {
                lemma_name_byte(name@, i as int);
                lemma_name_from(name@, 0);
            }
            return false;
        }
        i += 1;
    }
    proof {
        assert forall|i: int| 0 <= i < name@.len() implies (#[trigger] name@[i]) != 0x40 && (
        spec_character(name@, i) matches Some(character) ==> !spec_not_in_a_name(character)) by {
            assert(spec_name_byte(name@, i));
        }
    }
    true
}

/// Says what an optional parameter takes as a flag.
///
/// BO-14: an array a value each time; a boolean nothing, as giving the flag says
/// `true`, unless `true` is its default, where only a value can say `false`; and
/// everything else one value. BO-11: no precondition and no panic.
pub fn takes(shape: Shape) -> (r: Takes)
    ensures
        r == spec_takes(shape),
        // BO-14. In plain terms, one clause for each answer.
        r is Many <==> shape.array,
        r is Nothing <==> !shape.array && shape.boolean && !shape.default_true,
        r is One <==> !shape.array && (shape.boolean ==> shape.default_true),
{
    if shape.array {
        Takes::Many
    } else if shape.boolean && !shape.default_true {
        Takes::Nothing
    } else {
        Takes::One
    }
}

/// Says how many words a required parameter takes.
///
/// BO-14: an array one or more, a free string one or all that are left, and
/// everything else one. BO-11: no precondition and no panic.
pub fn fill(shape: Shape) -> (r: Fill)
    ensures
        r == spec_fill(shape),
        // BO-14. In plain terms, one clause for each answer.
        r is Many <==> shape.array,
        r is Text <==> !shape.array && shape.text,
        r is One <==> !shape.array && !shape.text,
{
    if shape.array {
        Fill::Many
    } else if shape.text {
        Fill::Text
    } else {
        Fill::One
    }
}

/// BO-1. Any text can be a word: in quotation marks, with a backslash before
/// each mark of that kind and each backslash (CL-12), it is one word, and
/// stands for itself again.
pub proof fn lemma_bo1_any_text_can_be_a_word(bytes: Seq<u8>, mark: u8)
    requires
        mark == b'"' || mark == b'\'',
        spec_in_marks(bytes, mark).len() <= usize::MAX,
    ensures
        ({
            let text = spec_in_marks(bytes, mark);
            &&& spec_value_words(text, Seq::empty(), 0) == Ok::<Seq<Span>, BrokenWords>(
                seq![spec_plain(0, text.len() as usize)],
            )
            &&& spec_unquote(text, Seq::empty(), 0, text.len() as int) == bytes
        }),
{
    let text = spec_in_marks(bytes, mark);
    let len = text.len() as int;
    assert(text.subrange(1, len - 1) =~= spec_escaped(bytes, mark));
    lemma_escaped(text, 1, bytes, mark);
    let word = spec_span(Seq::empty(), 0, len);
    assert(spec_words_on(text, Seq::empty(), len, seq![word]) == Ok::<Seq<Span>, BrokenWords>(
        seq![word],
    ));
}

/// BO-1. No word cuts a character, in a text where, as in every UTF-8 text, a
/// character starts behind each byte of ASCII, and where `from` and the
/// mentions stand at characters.
pub proof fn lemma_bo1_no_character_is_cut(text: Seq<u8>, mentions: Seq<Mention>, from: int)
    requires
        0 <= from <= text.len() <= usize::MAX,
        spec_boundary(text, from),
        forall|i: int|
            0 <= i < text.len() && (#[trigger] text[i]) < 0x80u8 ==> spec_boundary(text, i + 1),
        forall|i: int|
            0 <= i < mentions.len() ==> spec_boundary(text, (#[trigger] mentions[i]).start as int)
                && spec_boundary(text, mentions[i].end as int),
    ensures
        match spec_value_words(text, mentions, from) {
            Ok(words) => forall|i: int|
                0 <= i < words.len() ==> spec_boundary(text, (#[trigger] words[i]).start as int)
                    && spec_boundary(text, words[i].end as int),
            Err(BrokenWords::Malformed) => true,
            Err(BrokenWords::Unclosed { start, .. }) => spec_boundary(text, start as int),
            Err(BrokenWords::Behind { start, at, .. }) => spec_boundary(text, start as int)
                && spec_boundary(text, at as int),
        },
{
    lemma_uncut(text, mentions, from, Seq::empty());
}

/// BO-1, in values: white space, quotations, marks within a word, dashes, and
/// white space that parts no words.
pub proof fn lemma_bo1_words_in_values()
    ensures
// ` ab "c d"\n`.

        spec_value_words(
            seq![b' ', b'a', b'b', b' ', b'"', b'c', b' ', b'd', b'"', b'\n'],
            Seq::empty(),
            0,
        ) == Ok::<Seq<Span>, BrokenWords>(seq![spec_plain(1, 3), spec_plain(4, 9)]),
        // ``.
        spec_value_words(Seq::empty(), Seq::empty(), 0) == Ok::<Seq<Span>, BrokenWords>(
            Seq::empty(),
        ),
        // `a"b c"`: a mark within a word opens nothing.
        spec_value_words(seq![b'a', b'"', b'b', b' ', b'c', b'"'], Seq::empty(), 0) == Ok::<
            Seq<Span>,
            BrokenWords,
        >(seq![spec_plain(0, 3), spec_plain(4, 6)]),
        // `-x -- ''`: dashes are words here, and an empty quotation is one.
        spec_value_words(seq![b'-', b'x', b' ', b'-', b'-', b' ', b'\'', b'\''], Seq::empty(), 0)
            == Ok::<Seq<Span>, BrokenWords>(
            seq![spec_plain(0, 2), spec_plain(3, 5), spec_plain(6, 8)],
        ),
        // `x y`, from its second byte on.
        spec_value_words(seq![b'x', b' ', b'y'], Seq::empty(), 1) == Ok::<Seq<Span>, BrokenWords>(
            seq![spec_plain(2, 3)],
        ),
        // `a`, a vertical tab, `b`.
        spec_value_words(seq![b'a', 0x0b, b'b'], Seq::empty(), 0) == Ok::<Seq<Span>, BrokenWords>(
            seq![spec_plain(0, 3)],
        ),
{
    assert(spec_words_on(
        seq![b' ', b'a', b'b', b' ', b'"', b'c', b' ', b'd', b'"', b'\n'],
        Seq::empty(),
        0,
        Seq::empty(),
    ) == Ok::<Seq<Span>, BrokenWords>(seq![spec_plain(1, 3), spec_plain(4, 9)])) by (compute_only);
    assert(spec_words_on(Seq::empty(), Seq::empty(), 0, Seq::empty()) == Ok::<
        Seq<Span>,
        BrokenWords,
    >(Seq::empty())) by (compute_only);
    assert(spec_words_on(seq![b'a', b'"', b'b', b' ', b'c', b'"'], Seq::empty(), 0, Seq::empty())
        == Ok::<Seq<Span>, BrokenWords>(seq![spec_plain(0, 3), spec_plain(4, 6)]))
        by (compute_only);
    assert(spec_words_on(
        seq![b'-', b'x', b' ', b'-', b'-', b' ', b'\'', b'\''],
        Seq::empty(),
        0,
        Seq::empty(),
    ) == Ok::<Seq<Span>, BrokenWords>(seq![spec_plain(0, 2), spec_plain(3, 5), spec_plain(6, 8)]))
        by (compute_only);
    assert(spec_words_on(seq![b'x', b' ', b'y'], Seq::empty(), 1, Seq::empty()) == Ok::<
        Seq<Span>,
        BrokenWords,
    >(seq![spec_plain(2, 3)])) by (compute_only);
    assert(spec_words_on(seq![b'a', 0x0b, b'b'], Seq::empty(), 0, Seq::empty()) == Ok::<
        Seq<Span>,
        BrokenWords,
    >(seq![spec_plain(0, 3)])) by (compute_only);
}

/// BO-1, in values: a mention with white space in its name, one whose name
/// starts with a quotation mark, and one with a comma behind it.
pub proof fn lemma_bo1_mentions_in_values()
    ensures
// `x y z`, where `x y` is a mention.

        spec_value_words(seq![b'x', b' ', b'y', b' ', b'z'], seq![Mention { start: 0, end: 3 }], 0)
            == Ok::<Seq<Span>, BrokenWords>(
            seq![Span { start: 0, end: 3, holds: Holds::Mention(0) }, spec_plain(4, 5)],
        ),
        // `"x y`, a mention.
        spec_value_words(seq![b'"', b'x', b' ', b'y'], seq![Mention { start: 0, end: 4 }], 0)
            == Ok::<Seq<Span>, BrokenWords>(
            seq![Span { start: 0, end: 4, holds: Holds::Mention(0) }],
        ),
        // `x y, z`, where `x y` is a mention.
        spec_value_words(
            seq![b'x', b' ', b'y', b',', b' ', b'z'],
            seq![Mention { start: 0, end: 3 }],
            0,
        ) == Ok::<Seq<Span>, BrokenWords>(
            seq![Span { start: 0, end: 4, holds: Holds::Mixed }, spec_plain(5, 6)],
        ),
{
    assert(spec_words_on(
        seq![b'x', b' ', b'y', b' ', b'z'],
        seq![Mention { start: 0, end: 3 }],
        0,
        Seq::empty(),
    ) == Ok::<Seq<Span>, BrokenWords>(
        seq![Span { start: 0, end: 3, holds: Holds::Mention(0) }, spec_plain(4, 5)],
    )) by (compute_only);
    assert(spec_words_on(
        seq![b'"', b'x', b' ', b'y'],
        seq![Mention { start: 0, end: 4 }],
        0,
        Seq::empty(),
    ) == Ok::<Seq<Span>, BrokenWords>(seq![Span { start: 0, end: 4, holds: Holds::Mention(0) }]))
        by (compute_only);
    assert(spec_words_on(
        seq![b'x', b' ', b'y', b',', b' ', b'z'],
        seq![Mention { start: 0, end: 3 }],
        0,
        Seq::empty(),
    ) == Ok::<Seq<Span>, BrokenWords>(
        seq![Span { start: 0, end: 4, holds: Holds::Mixed }, spec_plain(5, 6)],
    )) by (compute_only);
}

/// BO-1, in values: a mark that a mention holds closes no quotation.
pub proof fn lemma_bo1_a_mark_in_a_mention_in_values()
    ensures
// `'o'b'`, where `o'b` is a mention.

        spec_value_words(
            seq![b'\'', b'o', b'\'', b'b', b'\''],
            seq![Mention { start: 1, end: 4 }],
            0,
        ) == Ok::<Seq<Span>, BrokenWords>(seq![Span { start: 0, end: 5, holds: Holds::Mixed }]),
        // `'s' b'`, where `s'` is a mention.
        spec_value_words(
            seq![b'\'', b's', b'\'', b' ', b'b', b'\''],
            seq![Mention { start: 1, end: 3 }],
            0,
        ) == Ok::<Seq<Span>, BrokenWords>(seq![Span { start: 0, end: 6, holds: Holds::Mixed }]),
{
    assert(spec_words_on(
        seq![b'\'', b'o', b'\'', b'b', b'\''],
        seq![Mention { start: 1, end: 4 }],
        0,
        Seq::empty(),
    ) == Ok::<Seq<Span>, BrokenWords>(seq![Span { start: 0, end: 5, holds: Holds::Mixed }]))
        by (compute_only);
    assert(spec_words_on(
        seq![b'\'', b's', b'\'', b' ', b'b', b'\''],
        seq![Mention { start: 1, end: 3 }],
        0,
        Seq::empty(),
    ) == Ok::<Seq<Span>, BrokenWords>(seq![Span { start: 0, end: 6, holds: Holds::Mixed }]))
        by (compute_only);
}

/// BO-2, in values: quotations without an end, one with something behind it,
/// the first of two, an offset past the end, and an empty mention.
pub proof fn lemma_bo2_broken_words_in_values()
    ensures
// `a "b c`.

        spec_value_words(seq![b'a', b' ', b'"', b'b', b' ', b'c'], Seq::empty(), 0) == Err::<
            Seq<Span>,
            BrokenWords,
        >(BrokenWords::Unclosed { before: 1, start: 2 }),
        // `"a\"`: the second mark is escaped.
        spec_value_words(seq![b'"', b'a', b'\\', b'"'], Seq::empty(), 0) == Err::<
            Seq<Span>,
            BrokenWords,
        >(BrokenWords::Unclosed { before: 0, start: 0 }),
        // `a 'b'c "`.
        spec_value_words(seq![b'a', b' ', b'\'', b'b', b'\'', b'c', b' ', b'"'], Seq::empty(), 0)
            == Err::<Seq<Span>, BrokenWords>(BrokenWords::Behind { before: 1, start: 2, at: 5 }),
        // `a`, from its third byte on.
        spec_value_words(seq![b'a'], Seq::empty(), 2) == Err::<Seq<Span>, BrokenWords>(
            BrokenWords::Malformed,
        ),
        // `a`, with a mention of nothing.
        spec_value_words(seq![b'a'], seq![Mention { start: 0, end: 0 }], 0) == Err::<
            Seq<Span>,
            BrokenWords,
        >(BrokenWords::Malformed),
{
    assert(spec_words_on(seq![b'a', b' ', b'"', b'b', b' ', b'c'], Seq::empty(), 0, Seq::empty())
        == Err::<Seq<Span>, BrokenWords>(BrokenWords::Unclosed { before: 1, start: 2 }))
        by (compute_only);
    assert(spec_words_on(seq![b'"', b'a', b'\\', b'"'], Seq::empty(), 0, Seq::empty()) == Err::<
        Seq<Span>,
        BrokenWords,
    >(BrokenWords::Unclosed { before: 0, start: 0 })) by (compute_only);
    assert(spec_words_on(
        seq![b'a', b' ', b'\'', b'b', b'\'', b'c', b' ', b'"'],
        Seq::empty(),
        0,
        Seq::empty(),
    ) == Err::<Seq<Span>, BrokenWords>(BrokenWords::Behind { before: 1, start: 2, at: 5 }))
        by (compute_only);
}

/// BO-3, in values.
pub proof fn lemma_bo3_shares_in_values()
    ensures
// A room, users and a number, for five words.

        spec_share(5, seq![Fill::One, Fill::Many, Fill::One]) == Ok::<Seq<Share>, Misfit>(
            seq![Share { from: 0, to: 1 }, Share { from: 1, to: 4 }, Share { from: 4, to: 5 }],
        ),
        // Two arrays: the first takes what is left over.
        spec_share(3, seq![Fill::Many, Fill::Many]) == Ok::<Seq<Share>, Misfit>(
            seq![Share { from: 0, to: 2 }, Share { from: 2, to: 3 }],
        ),
        // An array before a text: the array takes it.
        spec_share(4, seq![Fill::Many, Fill::Text]) == Ok::<Seq<Share>, Misfit>(
            seq![Share { from: 0, to: 3 }, Share { from: 3, to: 4 }],
        ),
        // A user and a text of three words.
        spec_share(4, seq![Fill::One, Fill::Text]) == Ok::<Seq<Share>, Misfit>(
            seq![Share { from: 0, to: 1 }, Share { from: 1, to: 4 }],
        ),
        // One word each.
        spec_share(2, seq![Fill::Text, Fill::Many]) == Ok::<Seq<Share>, Misfit>(
            seq![Share { from: 0, to: 1 }, Share { from: 1, to: 2 }],
        ),
        // Nothing for nothing.
        spec_share(0, Seq::empty()) == Ok::<Seq<Share>, Misfit>(Seq::empty()),
{
    assert(spec_share(5, seq![Fill::One, Fill::Many, Fill::One]) == Ok::<Seq<Share>, Misfit>(
        seq![Share { from: 0, to: 1 }, Share { from: 1, to: 4 }, Share { from: 4, to: 5 }],
    )) by (compute_only);
    assert(spec_share(3, seq![Fill::Many, Fill::Many]) == Ok::<Seq<Share>, Misfit>(
        seq![Share { from: 0, to: 2 }, Share { from: 2, to: 3 }],
    )) by (compute_only);
    assert(spec_share(4, seq![Fill::Many, Fill::Text]) == Ok::<Seq<Share>, Misfit>(
        seq![Share { from: 0, to: 3 }, Share { from: 3, to: 4 }],
    )) by (compute_only);
    assert(spec_share(4, seq![Fill::One, Fill::Text]) == Ok::<Seq<Share>, Misfit>(
        seq![Share { from: 0, to: 1 }, Share { from: 1, to: 4 }],
    )) by (compute_only);
    assert(spec_share(2, seq![Fill::Text, Fill::Many]) == Ok::<Seq<Share>, Misfit>(
        seq![Share { from: 0, to: 1 }, Share { from: 1, to: 2 }],
    )) by (compute_only);
    assert(spec_share(0, Seq::empty()) == Ok::<Seq<Share>, Misfit>(Seq::empty())) by (compute_only);
}

/// BO-4, in values.
pub proof fn lemma_bo4_misfits_in_values()
    ensures
        spec_share(0, seq![Fill::Text]) == Err::<Seq<Share>, Misfit>(
            Misfit::Missing { parameter: 0 },
        ),
        spec_share(1, seq![Fill::Many, Fill::One]) == Err::<Seq<Share>, Misfit>(
            Misfit::Missing { parameter: 1 },
        ),
        spec_share(1, Seq::empty()) == Err::<Seq<Share>, Misfit>(Misfit::TooMany { word: 0 }),
        // A text that is not last takes one word.
        spec_share(4, seq![Fill::Text, Fill::One]) == Err::<Seq<Share>, Misfit>(
            Misfit::TooMany { word: 2 },
        ),
{
    assert(spec_share(0, seq![Fill::Text]) == Err::<Seq<Share>, Misfit>(
        Misfit::Missing { parameter: 0 },
    )) by (compute_only);
    assert(spec_share(1, seq![Fill::Many, Fill::One]) == Err::<Seq<Share>, Misfit>(
        Misfit::Missing { parameter: 1 },
    )) by (compute_only);
    assert(spec_share(1, Seq::empty()) == Err::<Seq<Share>, Misfit>(Misfit::TooMany { word: 0 }))
        by (compute_only);
    assert(spec_share(4, seq![Fill::Text, Fill::One]) == Err::<Seq<Share>, Misfit>(
        Misfit::TooMany { word: 2 },
    )) by (compute_only);
}

/// BO-5. What the hint says of a word is what running does with it as things
/// stand: the word
/// lies in the share of its parameter; with too few words each has its own
/// parameter; and with too many exactly those too many have none.
pub proof fn lemma_bo5_the_hint_is_what_runs(word: int, words: int, parameters: Seq<Fill>)
    requires
        0 <= word < words <= usize::MAX,
        parameters.len() <= usize::MAX,
    ensures
        match spec_share(words, parameters) {
            Ok(shares) => spec_parameter_at(word, words, parameters) matches Some(at) && 0 <= at
                < shares.len() && shares[at].from <= word < shares[at].to,
            Err(Misfit::Missing { parameter }) => word < parameter && spec_parameter_at(
                word,
                words,
                parameters,
            ) == Some(word),
            Err(Misfit::TooMany { word: first }) => spec_parameter_at(word, words, parameters)
                == if word < first {
                Some(word)
            } else {
                None
            },
        },
{
    lemma_first_many(parameters, 0);
}

/// BO-5. The hint's range is where running may put the word, however many words
/// are typed behind it: no parameter outside the range gets it; both ends do,
/// where the words can still go round, which is where there are no more of them
/// than parameters or [`share`] succeeds as things stand; and a word without a
/// range is given to nobody.
pub proof fn lemma_bo5_the_range_is_where_it_may_come_to(
    word: int,
    words: int,
    parameters: Seq<Fill>,
)
    requires
        0 <= word < words <= usize::MAX,
        word + parameters.len() <= usize::MAX,
    ensures
        match spec_reach(word, words, parameters) {
            Some(reach) => {
                &&& forall|at: int| #[trigger]
                    spec_comes_to(word, words, parameters, at) ==> reach.first <= at <= reach.last
                &&& words <= parameters.len() || spec_share(words, parameters) is Ok ==> {
                    &&& spec_comes_to(word, words, parameters, reach.first as int)
                    &&& spec_comes_to(word, words, parameters, reach.last as int)
                }
            },
            None => forall|at: int| !(#[trigger] spec_comes_to(word, words, parameters, at)),
        },
{
    let count = parameters.len() as int;
    lemma_first_many(parameters, 0);
    if let Some(reach) = spec_reach(word, words, parameters) {
        if words <= count || spec_share(words, parameters) is Ok {
            let now = if words <= count {
                count
            } else {
                words
            };
            let shares = spec_share(now, parameters)->Ok_0;
            assert(shares[reach.last as int].from <= word < shares[reach.last as int].to);
            assert(spec_comes_to(word, words, parameters, reach.last as int));
            if reach.first != reach.last {
                let all = count + word - reach.first;
                let shares = spec_share(all, parameters)->Ok_0;
                assert(shares[reach.first as int].from <= word < shares[reach.first as int].to);
                assert(spec_comes_to(word, words, parameters, reach.first as int));
            }
        }
    }
}

/// BO-5, in values: the second word of `ban`, a room, users and a number, once
/// it is the last, for which the users come before the number; and others.
pub proof fn lemma_bo5_ranges_in_values()
    ensures
        ({
            let ban = seq![Fill::One, Fill::Many, Fill::One];
            // `a b c`, and the caret in `c`: the number, or one user more.
            &&& spec_reach(2, 3, ban) == Some(
                Reach { first: 1, last: 2 },
            )
            // The caret in `b`: a user, whatever follows.
            &&& spec_reach(1, 3, ban) == Some(
                Reach { first: 1, last: 1 },
            )
            // The caret in `a`: the room.
            &&& spec_reach(0, 3, ban) == Some(Reach { first: 0, last: 0 })
            &&& spec_reach(4, 5, ban) == Some(Reach { first: 1, last: 2 })
            &&& spec_reach(3, 5, ban) == Some(Reach { first: 1, last: 1 })
        }),
        // Without an array nothing moves, also where the words are too many.
        spec_reach(1, 2, seq![Fill::One, Fill::Text]) == Some(Reach { first: 1, last: 1 }),
        spec_reach(0, 3, seq![Fill::One, Fill::One]) == Some(Reach { first: 0, last: 0 }),
        spec_reach(2, 3, seq![Fill::One, Fill::One]) is None,
{
    assert(({
        let ban = seq![Fill::One, Fill::Many, Fill::One];
        &&& spec_reach(2, 3, ban) == Some(Reach { first: 1, last: 2 })
        &&& spec_reach(1, 3, ban) == Some(Reach { first: 1, last: 1 })
        &&& spec_reach(0, 3, ban) == Some(Reach { first: 0, last: 0 })
        &&& spec_reach(4, 5, ban) == Some(Reach { first: 1, last: 2 })
        &&& spec_reach(3, 5, ban) == Some(Reach { first: 1, last: 1 })
    })) by (compute_only);
    assert(spec_reach(1, 2, seq![Fill::One, Fill::Text]) == Some(Reach { first: 1, last: 1 }))
        by (compute_only);
    assert(spec_reach(0, 3, seq![Fill::One, Fill::One]) == Some(Reach { first: 0, last: 0 }))
        by (compute_only);
    assert(spec_reach(2, 3, seq![Fill::One, Fill::One]) is None) by (compute_only);
}

/// BO-5, in values: each word of five for a room, users and a number, the same
/// while they are typed one by one, and a word too many.
pub proof fn lemma_bo5_places_in_values()
    ensures
        ({
            let ban = seq![Fill::One, Fill::Many, Fill::One];
            &&& spec_parameter_at(0, 5, ban) == Some(0int)
            &&& spec_parameter_at(1, 5, ban) == Some(1int)
            &&& spec_parameter_at(3, 5, ban) == Some(1int)
            &&& spec_parameter_at(4, 5, ban) == Some(2int)
            &&& spec_parameter_at(1, 2, ban) == Some(1int)
            &&& spec_parameter_at(2, 3, ban) == Some(2int)
        }),
        spec_parameter_at(3, 4, seq![Fill::One, Fill::Text]) == Some(1int),
        spec_parameter_at(1, 3, seq![Fill::Text, Fill::One]) == Some(1int),
        spec_parameter_at(2, 3, seq![Fill::Text, Fill::One]) is None,
        spec_parameter_at(0, 1, Seq::empty()) is None,
{
    assert(({
        let ban = seq![Fill::One, Fill::Many, Fill::One];
        &&& spec_parameter_at(0, 5, ban) == Some(0int)
        &&& spec_parameter_at(1, 5, ban) == Some(1int)
        &&& spec_parameter_at(3, 5, ban) == Some(1int)
        &&& spec_parameter_at(4, 5, ban) == Some(2int)
        &&& spec_parameter_at(1, 2, ban) == Some(1int)
        &&& spec_parameter_at(2, 3, ban) == Some(2int)
    })) by (compute_only);
    assert(spec_parameter_at(3, 4, seq![Fill::One, Fill::Text]) == Some(1int)) by (compute_only);
    assert(spec_parameter_at(1, 3, seq![Fill::Text, Fill::One]) == Some(1int)) by (compute_only);
    assert(spec_parameter_at(2, 3, seq![Fill::Text, Fill::One]) is None) by (compute_only);
    assert(spec_parameter_at(0, 1, Seq::empty()) is None) by (compute_only);
}

/// BO-6. Every whole number within the ends is read back from how it is
/// written, and from a `-` before that, and none beyond them is.
pub proof fn lemma_bo6_what_is_written_is_read(number: nat)
    ensures
        spec_whole_number(spec_written(number)) == if number <= 9_007_199_254_740_991 {
            Some(number as int)
        } else {
            None
        },
        spec_whole_number(seq![b'-'] + spec_written(number)) == if number <= 9_007_199_254_740_991 {
            Some(-number)
        } else {
            None
        },
{
    let digits = spec_written(number);
    lemma_written(number);
    assert((seq![b'-'] + digits).drop_first() =~= digits);
}

/// BO-6, in values.
pub proof fn lemma_bo6_numbers_in_values()
    ensures
// `42`, `-7`, `007` and `-0`.

        spec_whole_number(seq![b'4', b'2']) == Some(42int),
        spec_whole_number(seq![b'-', b'7']) == Some(-7int),
        spec_whole_number(seq![b'0', b'0', b'7']) == Some(7int),
        spec_whole_number(seq![b'-', b'0']) == Some(0int),
        // Nothing, `-`, `+5`, `1.5`, `--1` and `5 `.
        spec_whole_number(Seq::empty()) is None,
        spec_whole_number(seq![b'-']) is None,
        spec_whole_number(seq![b'+', b'5']) is None,
        spec_whole_number(seq![b'1', b'.', b'5']) is None,
        spec_whole_number(seq![b'-', b'-', b'1']) is None,
        spec_whole_number(seq![b'5', b' ']) is None,
{
    reveal_with_fuel(spec_amount, 4);
}

/// BO-15, in values.
pub proof fn lemma_bo15_booleans_in_values()
    ensures
// `true`, `YES`, `Yes`, `False` and `nO`.

        spec_truth(seq![b't', b'r', b'u', b'e']) == Some(true),
        spec_truth(seq![b'Y', b'E', b'S']) == Some(true),
        spec_truth(seq![b'Y', b'e', b's']) == Some(true),
        spec_truth(seq![b'F', b'a', b'l', b's', b'e']) == Some(false),
        spec_truth(seq![b'n', b'O']) == Some(false),
        // Nothing, `1`, `on`, `y`, `yes.`, `not` and `ye\u{17f}`, whose last
        // letter is an `s` in lower case only.
        spec_truth(Seq::empty()) is None,
        spec_truth(seq![b'1']) is None,
        spec_truth(seq![b'o', b'n']) is None,
        spec_truth(seq![b'y']) is None,
        spec_truth(seq![b'y', b'e', b's', b'.']) is None,
        spec_truth(seq![b'n', b'o', b't']) is None,
        spec_truth(seq![b'y', b'e', 0xc5, 0xbf]) is None,
{
    assert(spec_truth(seq![b't', b'r', b'u', b'e']) == Some(true)) by (compute_only);
    assert(spec_truth(seq![b'Y', b'E', b'S']) == Some(true)) by (compute_only);
    assert(spec_truth(seq![b'Y', b'e', b's']) == Some(true)) by (compute_only);
    assert(spec_truth(seq![b'F', b'a', b'l', b's', b'e']) == Some(false)) by (compute_only);
    assert(spec_truth(seq![b'n', b'O']) == Some(false)) by (compute_only);
    assert(spec_truth(Seq::empty()) is None) by (compute_only);
    assert(spec_truth(seq![b'1']) is None) by (compute_only);
    assert(spec_truth(seq![b'o', b'n']) is None) by (compute_only);
    assert(spec_truth(seq![b'y']) is None) by (compute_only);
    assert(spec_truth(seq![b'y', b'e', b's', b'.']) is None) by (compute_only);
    assert(spec_truth(seq![b'n', b'o', b't']) is None) by (compute_only);
    assert(spec_truth(seq![b'y', b'e', 0xc5, 0xbf]) is None) by (compute_only);
}

/// BO-7, in values: what a word is that could be several.
pub proof fn lemma_bo7_variants_in_values()
    ensures
        ({
            let number = WordFacts { integer: true, server_name: true, ..spec_some_word() };
            let yes = WordFacts { boolean: true, server_name: true, ..spec_some_word() };
            let user = WordFacts { user: true, ..spec_some_word() };
            // `42` is a number before it is a server or a text.
            &&& spec_fit(seq![Kind::Text, Kind::ServerName, Kind::Integer], number) == Some(
                2int,
            )
            // `true` is a boolean before it is a server.
            &&& spec_fit(seq![Kind::ServerName, Kind::Boolean], yes) == Some(
                1int,
            )
            // A fixed value that it equals comes first, one that it does not never.
            &&& spec_fit(
                seq![
                    Kind::Integer,
                    Kind::Literal { equal: false, text: true },
                    Kind::Literal { equal: true, text: true },
                    Kind::Literal { equal: true, text: true },
                ],
                number,
            ) == Some(2int)
            // A user ID is a user before it is a text.
            &&& spec_fit(seq![Kind::Text, Kind::User], user) == Some(
                1int,
            )
            // And no number.
            &&& spec_fit(seq![Kind::Integer, Kind::Boolean], user) is None
            &&& spec_fit(
                Seq::empty(),
                user,
            ) is None
            // `"42"` is a text where a text is allowed, and else a number.
            &&& spec_fit(seq![Kind::Integer, Kind::Text], WordFacts { quoted: true, ..number })
                == Some(1int)
            &&& spec_fit(seq![Kind::Integer], WordFacts { quoted: true, ..number }) == Some(
                0int,
            )
            // The mention of somebody who is called `42` is that user.
            &&& spec_fit(
                seq![Kind::Integer, Kind::User],
                WordFacts { mentioned: true, user: true, ..number },
            ) == Some(1int)
        }),
{
    assert(({
        let number = WordFacts { integer: true, server_name: true, ..spec_some_word() };
        let yes = WordFacts { boolean: true, server_name: true, ..spec_some_word() };
        let user = WordFacts { user: true, ..spec_some_word() };
        &&& spec_fit(seq![Kind::Text, Kind::ServerName, Kind::Integer], number) == Some(2int)
        &&& spec_fit(seq![Kind::ServerName, Kind::Boolean], yes) == Some(1int)
        &&& spec_fit(
            seq![
                Kind::Integer,
                Kind::Literal { equal: false, text: true },
                Kind::Literal { equal: true, text: true },
                Kind::Literal { equal: true, text: true },
            ],
            number,
        ) == Some(2int)
        &&& spec_fit(seq![Kind::Text, Kind::User], user) == Some(1int)
        &&& spec_fit(seq![Kind::Integer, Kind::Boolean], user) is None
        &&& spec_fit(Seq::empty(), user) is None
        &&& spec_fit(seq![Kind::Integer, Kind::Text], WordFacts { quoted: true, ..number }) == Some(
            1int,
        )
        &&& spec_fit(seq![Kind::Integer], WordFacts { quoted: true, ..number }) == Some(0int)
        &&& spec_fit(
            seq![Kind::Integer, Kind::User],
            WordFacts { mentioned: true, user: true, ..number },
        ) == Some(1int)
    })) by (compute_only);
}

/// BO-7, in values: fixed values in quotation marks, and a word that a mention
/// is only a part of.
pub proof fn lemma_bo7_marks_and_mentions_in_values()
    ensures
        ({
            let number = WordFacts { integer: true, server_name: true, ..spec_some_word() };
            let quoted = WordFacts { quoted: true, ..number };
            let mixed = WordFacts { mixed: true, user: true, ..number };
            let fixed = Kind::Literal { equal: true, text: false };
            let word = Kind::Literal { equal: true, text: true };
            // `42` is the number 42 that is listed, and `"42"` is not.
            &&& spec_fit(seq![Kind::Text, fixed], number) == Some(1int)
            &&& spec_fit(seq![Kind::Text, fixed], quoted) == Some(0int)
            &&& spec_fit(
                seq![fixed],
                quoted,
            ) is None
            // `"42"` is the text 42 that is listed.
            &&& spec_fit(seq![Kind::Text, fixed, word], quoted) == Some(
                2int,
            )
            // `42` with both listed is the one listed first.
            &&& spec_fit(seq![word, fixed], number) == Some(
                0int,
            )
            // A mention with a comma behind it is a text, and nobody.
            &&& spec_fit(seq![Kind::User, Kind::Integer, word, Kind::Text], mixed) == Some(3int)
            &&& spec_fit(seq![Kind::User, Kind::Integer, Kind::ServerName, word], mixed) is None
        }),
{
    assert(({
        let number = WordFacts { integer: true, server_name: true, ..spec_some_word() };
        let quoted = WordFacts { quoted: true, ..number };
        let mixed = WordFacts { mixed: true, user: true, ..number };
        let fixed = Kind::Literal { equal: true, text: false };
        let word = Kind::Literal { equal: true, text: true };
        &&& spec_fit(seq![Kind::Text, fixed], number) == Some(1int)
        &&& spec_fit(seq![Kind::Text, fixed], quoted) == Some(0int)
        &&& spec_fit(seq![fixed], quoted) is None
        &&& spec_fit(seq![Kind::Text, fixed, word], quoted) == Some(2int)
        &&& spec_fit(seq![word, fixed], number) == Some(0int)
        &&& spec_fit(seq![Kind::User, Kind::Integer, word, Kind::Text], mixed) == Some(3int)
        &&& spec_fit(seq![Kind::User, Kind::Integer, Kind::ServerName, word], mixed) is None
    })) by (compute_only);
}

/// BO-7, in values: the order of the kinds, whole. A word that could be all of
/// them is a whole number, then a boolean, a user, a room alias, a room, an
/// event, a server name and at last a text.
pub proof fn lemma_bo7_the_order_in_values()
    ensures
        ({
            let all = WordFacts {
                integer: true,
                boolean: true,
                user: true,
                room_alias: true,
                room: true,
                event: true,
                server_name: true,
                ..spec_some_word()
            };
            // All eight kinds, the last that counts listed first.
            &&& spec_fit(
                seq![
                    Kind::Text,
                    Kind::ServerName,
                    Kind::Event,
                    Kind::Room,
                    Kind::RoomAlias,
                    Kind::User,
                    Kind::Boolean,
                    Kind::Integer,
                ],
                all,
            ) == Some(7int)
            // Without the kind that won, again and again.
            &&& spec_fit(
                seq![
                    Kind::Text,
                    Kind::ServerName,
                    Kind::Event,
                    Kind::Room,
                    Kind::RoomAlias,
                    Kind::User,
                    Kind::Boolean,
                ],
                all,
            ) == Some(6int)
            &&& spec_fit(
                seq![
                    Kind::Text,
                    Kind::ServerName,
                    Kind::Event,
                    Kind::Room,
                    Kind::RoomAlias,
                    Kind::User,
                ],
                all,
            ) == Some(5int)
            &&& spec_fit(
                seq![Kind::Text, Kind::ServerName, Kind::Event, Kind::Room, Kind::RoomAlias],
                all,
            ) == Some(4int)
            &&& spec_fit(seq![Kind::Text, Kind::ServerName, Kind::Event, Kind::Room], all) == Some(
                3int,
            )
            &&& spec_fit(seq![Kind::Text, Kind::ServerName, Kind::Event], all) == Some(2int)
            &&& spec_fit(seq![Kind::Text, Kind::ServerName], all) == Some(1int)
            &&& spec_fit(seq![Kind::Text], all) == Some(
                0int,
            )
            // A fixed number and a fixed text are one kind: the first listed.
            &&& spec_fit(
                seq![
                    Kind::Literal { equal: true, text: false },
                    Kind::Literal { equal: true, text: true },
                ],
                all,
            ) == Some(0int)
        }),
{
    assert(({
        let all = WordFacts {
            integer: true,
            boolean: true,
            user: true,
            room_alias: true,
            room: true,
            event: true,
            server_name: true,
            ..spec_some_word()
        };
        &&& spec_fit(
            seq![
                Kind::Text,
                Kind::ServerName,
                Kind::Event,
                Kind::Room,
                Kind::RoomAlias,
                Kind::User,
                Kind::Boolean,
                Kind::Integer,
            ],
            all,
        ) == Some(7int)
        &&& spec_fit(
            seq![
                Kind::Text,
                Kind::ServerName,
                Kind::Event,
                Kind::Room,
                Kind::RoomAlias,
                Kind::User,
                Kind::Boolean,
            ],
            all,
        ) == Some(6int)
        &&& spec_fit(
            seq![
                Kind::Text,
                Kind::ServerName,
                Kind::Event,
                Kind::Room,
                Kind::RoomAlias,
                Kind::User,
            ],
            all,
        ) == Some(5int)
        &&& spec_fit(
            seq![Kind::Text, Kind::ServerName, Kind::Event, Kind::Room, Kind::RoomAlias],
            all,
        ) == Some(4int)
        &&& spec_fit(seq![Kind::Text, Kind::ServerName, Kind::Event, Kind::Room], all) == Some(3int)
        &&& spec_fit(seq![Kind::Text, Kind::ServerName, Kind::Event], all) == Some(2int)
        &&& spec_fit(seq![Kind::Text, Kind::ServerName], all) == Some(1int)
        &&& spec_fit(seq![Kind::Text], all) == Some(0int)
        &&& spec_fit(
            seq![
                Kind::Literal { equal: true, text: false },
                Kind::Literal { equal: true, text: true },
            ],
            all,
        ) == Some(0int)
    })) by (compute_only);
}

/// BO-7, in values: each fact is of one kind. A word of which one thing is
/// known is of that kind, and of no other but a text.
pub proof fn lemma_bo7_each_fact_is_of_one_kind_in_values()
    ensures
        ({
            let none = spec_some_word();
            let kinds = seq![
                Kind::Integer,
                Kind::Boolean,
                Kind::User,
                Kind::RoomAlias,
                Kind::Room,
                Kind::Event,
                Kind::ServerName,
            ];
            // Among all kinds but a text.
            &&& spec_fit(kinds, WordFacts { integer: true, ..none }) == Some(0int)
            &&& spec_fit(kinds, WordFacts { boolean: true, ..none }) == Some(1int)
            &&& spec_fit(kinds, WordFacts { user: true, ..none }) == Some(2int)
            &&& spec_fit(kinds, WordFacts { room_alias: true, ..none }) == Some(3int)
            &&& spec_fit(kinds, WordFacts { room: true, ..none }) == Some(4int)
            &&& spec_fit(kinds, WordFacts { event: true, ..none }) == Some(5int)
            &&& spec_fit(kinds, WordFacts { server_name: true, ..none }) == Some(
                6int,
            )
            // Among all kinds but its own and a text.
            &&& spec_fit(
                seq![
                    Kind::Boolean,
                    Kind::User,
                    Kind::RoomAlias,
                    Kind::Room,
                    Kind::Event,
                    Kind::ServerName,
                ],
                WordFacts { integer: true, ..none },
            ) is None
            &&& spec_fit(
                seq![
                    Kind::Integer,
                    Kind::User,
                    Kind::RoomAlias,
                    Kind::Room,
                    Kind::Event,
                    Kind::ServerName,
                ],
                WordFacts { boolean: true, ..none },
            ) is None
            &&& spec_fit(
                seq![
                    Kind::Integer,
                    Kind::Boolean,
                    Kind::RoomAlias,
                    Kind::Room,
                    Kind::Event,
                    Kind::ServerName,
                ],
                WordFacts { user: true, ..none },
            ) is None
            &&& spec_fit(
                seq![
                    Kind::Integer,
                    Kind::Boolean,
                    Kind::User,
                    Kind::Room,
                    Kind::Event,
                    Kind::ServerName,
                ],
                WordFacts { room_alias: true, ..none },
            ) is None
            &&& spec_fit(
                seq![
                    Kind::Integer,
                    Kind::Boolean,
                    Kind::User,
                    Kind::RoomAlias,
                    Kind::Event,
                    Kind::ServerName,
                ],
                WordFacts { room: true, ..none },
            ) is None
            &&& spec_fit(
                seq![
                    Kind::Integer,
                    Kind::Boolean,
                    Kind::User,
                    Kind::RoomAlias,
                    Kind::Room,
                    Kind::ServerName,
                ],
                WordFacts { event: true, ..none },
            ) is None
            &&& spec_fit(
                seq![
                    Kind::Integer,
                    Kind::Boolean,
                    Kind::User,
                    Kind::RoomAlias,
                    Kind::Room,
                    Kind::Event,
                ],
                WordFacts { server_name: true, ..none },
            ) is None
        }),
{
    assert(({
        let none = spec_some_word();
        let kinds = seq![
            Kind::Integer,
            Kind::Boolean,
            Kind::User,
            Kind::RoomAlias,
            Kind::Room,
            Kind::Event,
            Kind::ServerName,
        ];
        &&& spec_fit(kinds, WordFacts { integer: true, ..none }) == Some(0int)
        &&& spec_fit(kinds, WordFacts { boolean: true, ..none }) == Some(1int)
        &&& spec_fit(kinds, WordFacts { user: true, ..none }) == Some(2int)
        &&& spec_fit(kinds, WordFacts { room_alias: true, ..none }) == Some(3int)
        &&& spec_fit(kinds, WordFacts { room: true, ..none }) == Some(4int)
        &&& spec_fit(kinds, WordFacts { event: true, ..none }) == Some(5int)
        &&& spec_fit(kinds, WordFacts { server_name: true, ..none }) == Some(6int)
        &&& spec_fit(
            seq![
                Kind::Boolean,
                Kind::User,
                Kind::RoomAlias,
                Kind::Room,
                Kind::Event,
                Kind::ServerName,
            ],
            WordFacts { integer: true, ..none },
        ) is None
        &&& spec_fit(
            seq![
                Kind::Integer,
                Kind::User,
                Kind::RoomAlias,
                Kind::Room,
                Kind::Event,
                Kind::ServerName,
            ],
            WordFacts { boolean: true, ..none },
        ) is None
        &&& spec_fit(
            seq![
                Kind::Integer,
                Kind::Boolean,
                Kind::RoomAlias,
                Kind::Room,
                Kind::Event,
                Kind::ServerName,
            ],
            WordFacts { user: true, ..none },
        ) is None
        &&& spec_fit(
            seq![
                Kind::Integer,
                Kind::Boolean,
                Kind::User,
                Kind::Room,
                Kind::Event,
                Kind::ServerName,
            ],
            WordFacts { room_alias: true, ..none },
        ) is None
        &&& spec_fit(
            seq![
                Kind::Integer,
                Kind::Boolean,
                Kind::User,
                Kind::RoomAlias,
                Kind::Event,
                Kind::ServerName,
            ],
            WordFacts { room: true, ..none },
        ) is None
        &&& spec_fit(
            seq![
                Kind::Integer,
                Kind::Boolean,
                Kind::User,
                Kind::RoomAlias,
                Kind::Room,
                Kind::ServerName,
            ],
            WordFacts { event: true, ..none },
        ) is None
        &&& spec_fit(
            seq![
                Kind::Integer,
                Kind::Boolean,
                Kind::User,
                Kind::RoomAlias,
                Kind::Room,
                Kind::Event,
            ],
            WordFacts { server_name: true, ..none },
        ) is None
    })) by (compute_only);
}

/// BO-7, in values: what a word in quotation marks and a mention can still be,
/// kind by kind.
pub proof fn lemma_bo7_quoted_and_mentioned_in_values()
    ensures
        ({
            let all = WordFacts {
                integer: true,
                boolean: true,
                user: true,
                room_alias: true,
                room: true,
                event: true,
                server_name: true,
                ..spec_some_word()
            };
            let quoted = WordFacts { quoted: true, ..all };
            let mention = WordFacts { mentioned: true, ..all };
            // In quotation marks, where the type has no text.
            &&& spec_fit(seq![Kind::Integer], quoted) == Some(0int)
            &&& spec_fit(seq![Kind::Boolean], quoted) == Some(0int)
            &&& spec_fit(seq![Kind::User], quoted) == Some(0int)
            &&& spec_fit(seq![Kind::RoomAlias], quoted) == Some(0int)
            &&& spec_fit(seq![Kind::Room], quoted) == Some(0int)
            &&& spec_fit(seq![Kind::Event], quoted) == Some(0int)
            &&& spec_fit(seq![Kind::ServerName], quoted) == Some(
                0int,
            )
            // A mention names a user, a room or an event, and can be sent as a text.
            &&& spec_fit(seq![Kind::User], mention) == Some(0int)
            &&& spec_fit(seq![Kind::RoomAlias], mention) == Some(0int)
            &&& spec_fit(seq![Kind::Room], mention) == Some(0int)
            &&& spec_fit(seq![Kind::Event], mention) == Some(0int)
            &&& spec_fit(seq![Kind::Text], mention) == Some(
                0int,
            )
            // And it is never what its text says.
            &&& spec_fit(seq![Kind::Integer, Kind::Boolean, Kind::ServerName], mention) is None
        }),
{
    assert(({
        let all = WordFacts {
            integer: true,
            boolean: true,
            user: true,
            room_alias: true,
            room: true,
            event: true,
            server_name: true,
            ..spec_some_word()
        };
        let quoted = WordFacts { quoted: true, ..all };
        let mention = WordFacts { mentioned: true, ..all };
        &&& spec_fit(seq![Kind::Integer], quoted) == Some(0int)
        &&& spec_fit(seq![Kind::Boolean], quoted) == Some(0int)
        &&& spec_fit(seq![Kind::User], quoted) == Some(0int)
        &&& spec_fit(seq![Kind::RoomAlias], quoted) == Some(0int)
        &&& spec_fit(seq![Kind::Room], quoted) == Some(0int)
        &&& spec_fit(seq![Kind::Event], quoted) == Some(0int)
        &&& spec_fit(seq![Kind::ServerName], quoted) == Some(0int)
        &&& spec_fit(seq![Kind::User], mention) == Some(0int)
        &&& spec_fit(seq![Kind::RoomAlias], mention) == Some(0int)
        &&& spec_fit(seq![Kind::Room], mention) == Some(0int)
        &&& spec_fit(seq![Kind::Event], mention) == Some(0int)
        &&& spec_fit(seq![Kind::Text], mention) == Some(0int)
        &&& spec_fit(seq![Kind::Integer, Kind::Boolean, Kind::ServerName], mention) is None
    })) by (compute_only);
}

/// BO-7, in values: a fixed value against a mention, and before every other
/// kind.
pub proof fn lemma_bo7_a_fixed_value_in_values()
    ensures
        ({
            let all = WordFacts {
                integer: true,
                boolean: true,
                user: true,
                room_alias: true,
                room: true,
                event: true,
                server_name: true,
                ..spec_some_word()
            };
            let mention = WordFacts { mentioned: true, user: true, ..spec_some_word() };
            let word = Kind::Literal { equal: true, text: true };
            let fixed = Kind::Literal { equal: true, text: false };
            // A mention is none, a text or not, also where nothing else fits.
            &&& spec_fit(seq![word], mention) is None
            &&& spec_fit(seq![fixed], mention) is None
            &&& spec_fit(seq![word, fixed], mention) is None
            &&& spec_fit(seq![word, Kind::Text], mention) == Some(
                1int,
            )
            // With a text and a user listed it is the user.
            &&& spec_fit(seq![Kind::Text, Kind::User], mention) == Some(1int)
            &&& spec_fit(seq![Kind::User, Kind::Text], mention) == Some(
                0int,
            )
            // A word that could be all kinds is the fixed value.
            &&& spec_fit(
                seq![
                    Kind::Text,
                    Kind::ServerName,
                    Kind::Event,
                    Kind::Room,
                    Kind::RoomAlias,
                    Kind::User,
                    Kind::Boolean,
                    Kind::Integer,
                    fixed,
                ],
                all,
            ) == Some(
                8int,
            )
            // In quotation marks too, where the value is a text.
            &&& spec_fit(
                seq![
                    Kind::Text,
                    Kind::ServerName,
                    Kind::Event,
                    Kind::Room,
                    Kind::RoomAlias,
                    Kind::User,
                    Kind::Boolean,
                    Kind::Integer,
                    word,
                ],
                WordFacts { quoted: true, ..all },
            ) == Some(8int)
        }),
{
    assert(({
        let all = WordFacts {
            integer: true,
            boolean: true,
            user: true,
            room_alias: true,
            room: true,
            event: true,
            server_name: true,
            ..spec_some_word()
        };
        let mention = WordFacts { mentioned: true, user: true, ..spec_some_word() };
        let word = Kind::Literal { equal: true, text: true };
        let fixed = Kind::Literal { equal: true, text: false };
        &&& spec_fit(seq![word], mention) is None
        &&& spec_fit(seq![fixed], mention) is None
        &&& spec_fit(seq![word, fixed], mention) is None
        &&& spec_fit(seq![word, Kind::Text], mention) == Some(1int)
        &&& spec_fit(seq![Kind::Text, Kind::User], mention) == Some(1int)
        &&& spec_fit(seq![Kind::User, Kind::Text], mention) == Some(0int)
        &&& spec_fit(
            seq![
                Kind::Text,
                Kind::ServerName,
                Kind::Event,
                Kind::Room,
                Kind::RoomAlias,
                Kind::User,
                Kind::Boolean,
                Kind::Integer,
                fixed,
            ],
            all,
        ) == Some(8int)
        &&& spec_fit(
            seq![
                Kind::Text,
                Kind::ServerName,
                Kind::Event,
                Kind::Room,
                Kind::RoomAlias,
                Kind::User,
                Kind::Boolean,
                Kind::Integer,
                word,
            ],
            WordFacts { quoted: true, ..all },
        ) == Some(8int)
    })) by (compute_only);
}

/// BO-8, in values: a required parameter, an optional one of a type Kyubi does
/// not know, whose default counts for nothing, and an optional one it knows.
pub proof fn lemma_bo8_kept_in_values()
    ensures
        ({
            let room = ParameterFacts {
                key: 1,
                optional: false,
                readable: true,
                default_fits: true,
                typable: true,
            };
            let odd = ParameterFacts {
                key: 2,
                optional: true,
                readable: false,
                default_fits: false,
                typable: true,
            };
            let reason = ParameterFacts {
                key: 3,
                optional: true,
                readable: true,
                default_fits: true,
                typable: true,
            };
            &&& spec_kept(seq![room, odd, reason]) == Some(seq![0usize, 2usize])
            &&& spec_kept(seq![room, ParameterFacts { optional: false, ..odd }]) is None
            &&& spec_kept(
                seq![room, ParameterFacts { default_fits: false, ..reason }],
            ) is None
            // One key twice hides the command, also where one is left out.
            &&& spec_kept(seq![room, ParameterFacts { key: 1, ..odd }]) is None
            &&& spec_kept(Seq::empty()) == Some(
                Seq::<usize>::empty(),
            )
            // A key that cannot be typed: an optional parameter is left out, a
            // required one is not, and a wrong default hides the command still.
            &&& spec_kept(seq![room, ParameterFacts { typable: false, ..reason }]) == Some(
                seq![0usize],
            )
            &&& spec_kept(seq![ParameterFacts { typable: false, ..room }, reason]) == Some(
                seq![0usize, 1usize],
            )
            &&& spec_kept(
                seq![ParameterFacts { typable: false, default_fits: false, ..reason }],
            ) is None
        }),
{
    assert(({
        let room = ParameterFacts {
            key: 1,
            optional: false,
            readable: true,
            default_fits: true,
            typable: true,
        };
        let odd = ParameterFacts {
            key: 2,
            optional: true,
            readable: false,
            default_fits: false,
            typable: true,
        };
        let reason = ParameterFacts {
            key: 3,
            optional: true,
            readable: true,
            default_fits: true,
            typable: true,
        };
        &&& spec_kept(seq![room, odd, reason]) == Some(seq![0usize, 2usize])
        &&& spec_kept(seq![room, ParameterFacts { optional: false, ..odd }]) is None
        &&& spec_kept(seq![room, ParameterFacts { default_fits: false, ..reason }]) is None
        &&& spec_kept(seq![room, ParameterFacts { key: 1, ..odd }]) is None
        &&& spec_kept(Seq::empty()) == Some(Seq::<usize>::empty())
        &&& spec_kept(seq![room, ParameterFacts { typable: false, ..reason }]) == Some(seq![0usize])
        &&& spec_kept(seq![ParameterFacts { typable: false, ..room }, reason]) == Some(
            seq![0usize, 1usize],
        )
        &&& spec_kept(
            seq![ParameterFacts { typable: false, default_fits: false, ..reason }],
        ) is None
    })) by (compute_only);
}

/// BO-9, in values: a bot that left, a command that is hidden, one described
/// twice, and one of the same name by another bot.
pub proof fn lemma_bo9_offered_in_values()
    ensures
        ({
            let mine = BotCommand { bot: 1, local: 5, name: 7 };
            let other = BotCommand { bot: 2, local: 5, name: 7 };
            spec_offered(
                seq![
                    Described { command: mine, joined: false, usable: true },
                    Described { command: mine, joined: true, usable: false },
                    Described { command: mine, joined: true, usable: true },
                    Described { command: other, joined: true, usable: true },
                    Described { command: mine, joined: true, usable: true },
                    Described {
                        command: BotCommand { bot: 1, local: 5, name: 8 },
                        joined: true,
                        usable: true,
                    },
                ],
            ) == seq![2usize, 3usize, 5usize]
        }),
{
    assert(({
        let mine = BotCommand { bot: 1, local: 5, name: 7 };
        let other = BotCommand { bot: 2, local: 5, name: 7 };
        spec_offered(
            seq![
                Described { command: mine, joined: false, usable: true },
                Described { command: mine, joined: true, usable: false },
                Described { command: mine, joined: true, usable: true },
                Described { command: other, joined: true, usable: true },
                Described { command: mine, joined: true, usable: true },
                Described {
                    command: BotCommand { bot: 1, local: 5, name: 8 },
                    joined: true,
                    usable: true,
                },
            ],
        ) == seq![2usize, 3usize, 5usize]
    })) by (compute_only);
}

/// BO-10. No bot takes a name of Kyubi's own, whatever the bots of the room
/// describe; and every command that is offered can be run by naming its bot
/// whole, whatever Kyubi and other bots call theirs.
pub proof fn lemma_bo10_no_bot_stands_in_the_way(own: bool, described: Seq<Described>, at: int)
    requires
        described.len() <= usize::MAX,
        spec_is_offered(described, at),
    ensures
        spec_resolve(true, Asked::Plain, described[at].command.name, described) is Own,
        spec_resolve(
            own,
            Asked::Bot(described[at].command.bot),
            described[at].command.name,
            described,
        ) == Resolved::Bot(at as usize),
{
    let command = described[at].command;
    let asked = Asked::Bot(command.bot);
    lemma_resolve(own, asked, command.name, described);
    assert(spec_is_meant(described, at, asked, command.name));
}

/// BO-10 and BO-12, for the values below. Bots 1 and 2 are `helper` of two
/// servers, 3 is `gatekeeper` and 4 has left. Both helpers have the name 7, bot
/// 1 has 8 too, twice, bot 3 has 7 and 9, and bot 4 has 9. The first
/// description of bot 1's 7 is of no use.
pub open spec fn spec_some_bots() -> Seq<Described> {
    let one = BotCommand { bot: 1, local: 5, name: 7 };
    let left = BotCommand { bot: 4, local: 6, name: 9 };
    seq![
        Described { command: one, joined: true, usable: false },
        Described { command: left, joined: false, usable: true },
        Described { command: one, joined: true, usable: true },
        Described { command: BotCommand { bot: 2, ..one }, joined: true, usable: true },
        Described { command: BotCommand { bot: 1, local: 5, name: 8 }, joined: true, usable: true },
        Described { command: BotCommand { bot: 1, local: 5, name: 8 }, joined: true, usable: true },
        Described { command: BotCommand { bot: 3, local: 6, name: 7 }, joined: true, usable: true },
        Described { command: BotCommand { bot: 3, local: 6, name: 9 }, joined: true, usable: true },
    ]
}

/// BO-10, in values.
pub proof fn lemma_bo10_names_in_values()
    ensures
        ({
            let all = spec_some_bots();
            // Three bots have 7.
            &&& spec_resolve(false, Asked::Plain, 7, all) is Ambiguous
            &&& spec_resolve(false, Asked::Local(5), 7, all) is Ambiguous
            &&& spec_resolve(false, Asked::Local(6), 7, all) == Resolved::Bot(6)
            &&& spec_resolve(false, Asked::Bot(1), 7, all) == Resolved::Bot(2)
            &&& spec_resolve(false, Asked::Bot(2), 7, all) == Resolved::Bot(
                3,
            )
            // One bot has 8, twice, and one that is in the room has 9.
            &&& spec_resolve(false, Asked::Plain, 8, all) == Resolved::Bot(4)
            &&& spec_resolve(false, Asked::Plain, 9, all) == Resolved::Bot(7)
            &&& spec_resolve(false, Asked::Bot(4), 9, all) is Unknown
            &&& spec_resolve(false, Asked::Plain, 3, all) is Unknown
            &&& spec_resolve(false, Asked::Local(6), 8, all) is Unknown
            &&& spec_resolve(
                false,
                Asked::Nobody,
                7,
                all,
            ) is Unknown
            // Kyubi has the name too.
            &&& spec_resolve(true, Asked::Plain, 7, all) is Own
            &&& spec_resolve(true, Asked::Bot(2), 7, all) == Resolved::Bot(3)
            &&& spec_resolve(true, Asked::Local(5), 7, all) is Ambiguous
            &&& spec_resolve(true, Asked::Nobody, 7, all) is Unknown
        }),
{
    assert(({
        let all = spec_some_bots();
        &&& spec_resolve(false, Asked::Plain, 7, all) is Ambiguous
        &&& spec_resolve(false, Asked::Local(5), 7, all) is Ambiguous
        &&& spec_resolve(false, Asked::Local(6), 7, all) == Resolved::Bot(6)
        &&& spec_resolve(false, Asked::Bot(1), 7, all) == Resolved::Bot(2)
        &&& spec_resolve(false, Asked::Bot(2), 7, all) == Resolved::Bot(3)
        &&& spec_resolve(false, Asked::Plain, 8, all) == Resolved::Bot(4)
        &&& spec_resolve(false, Asked::Plain, 9, all) == Resolved::Bot(7)
        &&& spec_resolve(false, Asked::Bot(4), 9, all) is Unknown
        &&& spec_resolve(false, Asked::Plain, 3, all) is Unknown
        &&& spec_resolve(false, Asked::Local(6), 8, all) is Unknown
        &&& spec_resolve(false, Asked::Nobody, 7, all) is Unknown
        &&& spec_resolve(true, Asked::Plain, 7, all) is Own
        &&& spec_resolve(true, Asked::Bot(2), 7, all) == Resolved::Bot(3)
        &&& spec_resolve(true, Asked::Local(5), 7, all) is Ambiguous
        &&& spec_resolve(true, Asked::Nobody, 7, all) is Unknown
    })) by (compute_only);
}

/// BO-12, in values.
pub proof fn lemma_bo12_forms_in_values()
    ensures
        ({
            let all = spec_some_bots();
            // Two helpers have 7, and one gatekeeper that is in the room.
            &&& spec_form(false, 2, all) == Some(Written::Whole)
            &&& spec_form(false, 3, all) == Some(Written::Whole)
            &&& spec_form(false, 6, all) == Some(
                Written::Local,
            )
            // Only one bot has 8, and only one that is in the room has 9.
            &&& spec_form(false, 4, all) == Some(Written::Name)
            &&& spec_form(false, 7, all) == Some(
                Written::Name,
            )
            // Kyubi has it too.
            &&& spec_form(true, 4, all) == Some(
                Written::Local,
            )
            // Hidden, of a bot that left, a second one, and no description.
            &&& spec_form(false, 0, all) is None
            &&& spec_form(false, 1, all) is None
            &&& spec_form(false, 5, all) is None
            &&& spec_form(false, 8, all) is None
        }),
{
    assert(({
        let all = spec_some_bots();
        &&& spec_form(false, 2, all) == Some(Written::Whole)
        &&& spec_form(false, 3, all) == Some(Written::Whole)
        &&& spec_form(false, 6, all) == Some(Written::Local)
        &&& spec_form(false, 4, all) == Some(Written::Name)
        &&& spec_form(false, 7, all) == Some(Written::Name)
        &&& spec_form(true, 4, all) == Some(Written::Local)
        &&& spec_form(false, 0, all) is None
        &&& spec_form(false, 1, all) is None
        &&& spec_form(false, 5, all) is None
        &&& spec_form(false, 8, all) is None
    })) by (compute_only);
}

/// BO-10 and BO-12, in values: one bot has two numbers for its localpart, which
/// the shell never gives it. Its first description is offered and the other is
/// not, so the other is not meant, by no name, and has no form.
pub proof fn lemma_bo10_only_what_is_offered_in_values()
    ensures
        ({
            let one = Described {
                command: BotCommand { bot: 1, local: 5, name: 7 },
                joined: true,
                usable: true,
            };
            let odd = Described { command: BotCommand { local: 6, ..one.command }, ..one };
            let two = Described { command: BotCommand { bot: 2, ..odd.command }, ..one };
            &&& spec_resolve(false, Asked::Local(6), 7, seq![one, odd]) is Unknown
            &&& spec_resolve(false, Asked::Local(5), 7, seq![one, odd]) == Resolved::Bot(0)
            &&& spec_resolve(false, Asked::Bot(1), 7, seq![one, odd]) == Resolved::Bot(0)
            &&& spec_resolve(false, Asked::Plain, 7, seq![one, odd]) == Resolved::Bot(0)
            &&& spec_form(false, 0, seq![one, odd]) == Some(Written::Name)
            &&& spec_form(true, 0, seq![one, odd]) == Some(Written::Local)
            &&& spec_form(
                false,
                1,
                seq![one, odd],
            ) is None
            // It stands in no other bot's way.
            &&& spec_resolve(false, Asked::Local(6), 7, seq![one, odd, two]) == Resolved::Bot(2)
            &&& spec_form(false, 2, seq![one, odd, two]) == Some(Written::Local)
        }),
{
    assert(({
        let one = Described {
            command: BotCommand { bot: 1, local: 5, name: 7 },
            joined: true,
            usable: true,
        };
        let odd = Described { command: BotCommand { local: 6, ..one.command }, ..one };
        let two = Described { command: BotCommand { bot: 2, ..odd.command }, ..one };
        &&& spec_resolve(false, Asked::Local(6), 7, seq![one, odd]) is Unknown
        &&& spec_resolve(false, Asked::Local(5), 7, seq![one, odd]) == Resolved::Bot(0)
        &&& spec_resolve(false, Asked::Bot(1), 7, seq![one, odd]) == Resolved::Bot(0)
        &&& spec_resolve(false, Asked::Plain, 7, seq![one, odd]) == Resolved::Bot(0)
        &&& spec_form(false, 0, seq![one, odd]) == Some(Written::Name)
        &&& spec_form(true, 0, seq![one, odd]) == Some(Written::Local)
        &&& spec_form(false, 1, seq![one, odd]) is None
        &&& spec_resolve(false, Asked::Local(6), 7, seq![one, odd, two]) == Resolved::Bot(2)
        &&& spec_form(false, 2, seq![one, odd, two]) == Some(Written::Local)
    })) by (compute_only);
}

/// BO-12 and BO-13. A handle reads back: with a name and a localpart that can be
/// typed, `/name@localpart` is one word, and so is `/name@localpart:server`,
/// where `server` is what follows the localpart, its colon with it; and the only
/// `@` in it is the one between the name and the bot.
pub proof fn lemma_bo12_a_handle_reads_back(name: Seq<u8>, local: Seq<u8>, server: Seq<u8>)
    requires
        spec_name_typable(name),
        spec_name_typable(local),
        forall|i: int|
            0 <= i < server.len() ==> 0x21 <= #[trigger] server[i] <= 0x7e && server[i] != 0x40,
    ensures
        ({
            let text = seq![b'/'] + name + seq![b'@'] + local + server;
            &&& spec_word_start(text, Seq::empty(), 0) == 0
            &&& spec_word_end(text, Seq::empty(), 0) == text.len()
            &&& forall|i: int|
                0 <= i < text.len() ==> (#[trigger] text[i] == 0x40 <==> i == 1 + name.len())
        }),
{
    let text = seq![b'/'] + name + seq![b'@'] + local + server;
    lemma_name_from(name, 0);
    lemma_name_from(local, 0);
    assert forall|i: int| 0 <= i < text.len() implies !spec_space(#[trigger] text[i]) && (text[i]
        == 0x40 <==> i == 1 + name.len()) by {
        let behind = 2 + name.len() as int;
        if 1 <= i < 1 + name.len() {
            assert(spec_name_byte(name, i - 1));
        } else if behind <= i < behind + local.len() {
            assert(spec_name_byte(local, i - behind));
        }
    }
    lemma_word_start_is(text, Seq::empty(), 0, 0);
    lemma_word_end_is(text, Seq::empty(), 0, text.len() as int);
}

/// BO-13. What the rules are for: a key that can be typed is a long name that
/// component 114 finds, with no white space in it that hides a flag (CL-2 and
/// CL-8); and a name that can be typed is one word.
pub proof fn lemma_bo13_what_is_typable_is_found(key: Seq<u8>, name: Seq<u8>)
    ensures
        spec_key_typable(key) ==> spec_typable(key) && forall|at: int|
            1 <= at <= key.len() ==> !(#[trigger] spec_behind_wide(key, at)),
        spec_name_typable(name) ==> spec_word_start(name, Seq::empty(), 0) == 0 && spec_word_end(
            name,
            Seq::empty(),
            0,
        ) == name.len(),
{
    if spec_key_typable(key) {
        lemma_key_from(key, 0);
        lemma_typable_from(key, 0);
        assert forall|at: int| 1 <= at <= key.len() implies !(#[trigger] spec_behind_wide(
            key,
            at,
        )) by {
            assert(forall|i: int|
                0 <= i < key.len() ==> spec_key_byte(#[trigger] key[i]) && key[i] < 0x80);
        }
    }
    if spec_name_typable(name) {
        lemma_name_from(name, 0);
        assert forall|i: int| 0 <= i < name.len() implies !spec_space(#[trigger] name[i]) by {
            assert(spec_name_byte(name, i));
        }
        lemma_word_start_is(name, Seq::empty(), 0, 0);
        lemma_word_end_is(name, Seq::empty(), 0, name.len() as int);
    }
}

/// BO-13, in values.
pub proof fn lemma_bo13_typable_in_values()
    ensures
// `dry-run`, `7` and `A-`.

        spec_key_typable(seq![b'd', b'r', b'y', b'-', b'r', b'u', b'n']),
        spec_key_typable(seq![b'7']),
        spec_key_typable(seq![b'A', b'-']),
        // Nothing, `-a`, `a_b`, `a=b`, `a b` and `\u{e9}`.
        !spec_key_typable(Seq::empty()),
        !spec_key_typable(seq![b'-', b'a']),
        !spec_key_typable(seq![b'a', b'_', b'b']),
        !spec_key_typable(seq![b'a', b'=', b'b']),
        !spec_key_typable(seq![b'a', b' ', b'b']),
        !spec_key_typable(seq![0xc3, 0xa9]),
        // `rooms-add`, `a/b`, `\u{e9}`, `-`, and `\u{430}`, which looks like an
        // `a`.
        spec_name_typable(seq![b'r', b'o', b'o', b'm', b's', b'-', b'a', b'd', b'd']),
        spec_name_typable(seq![b'a', b'/', b'b']),
        spec_name_typable(seq![0xc3, 0xa9]),
        spec_name_typable(seq![b'-']),
        spec_name_typable(seq![0xd0, 0xb0]),
        // Nothing, `/a`, `a@b`, `a b`, a tab, a DEL, and `a` with U+00A0,
        // U+200B or U+3000 behind it.
        !spec_name_typable(Seq::empty()),
        !spec_name_typable(seq![b'/', b'a']),
        !spec_name_typable(seq![b'a', b'@', b'b']),
        !spec_name_typable(seq![b'a', b' ', b'b']),
        !spec_name_typable(seq![b'a', 0x09]),
        !spec_name_typable(seq![b'a', 0x7f]),
        !spec_name_typable(seq![b'a', 0xc2, 0xa0]),
        !spec_name_typable(seq![b'a', 0xe2, 0x80, 0x8b]),
        !spec_name_typable(seq![b'a', 0xe3, 0x80, 0x80]),
        // `a` with U+0085, U+00AD, U+061C, U+180E, U+200D, U+202E, U+2066,
        // U+FE0F, U+FEFF or U+E0061 behind it.
        !spec_name_typable(seq![b'a', 0xc2, 0x85]),
        !spec_name_typable(seq![b'a', 0xc2, 0xad]),
        !spec_name_typable(seq![b'a', 0xd8, 0x9c]),
        !spec_name_typable(seq![b'a', 0xe1, 0xa0, 0x8e]),
        !spec_name_typable(seq![b'a', 0xe2, 0x80, 0x8d]),
        !spec_name_typable(seq![b'a', 0xe2, 0x80, 0xae]),
        !spec_name_typable(seq![b'a', 0xe2, 0x81, 0xa6]),
        !spec_name_typable(seq![b'a', 0xef, 0xb8, 0x8f]),
        !spec_name_typable(seq![b'a', 0xef, 0xbb, 0xbf]),
        !spec_name_typable(seq![b'a', 0xf3, 0xa0, 0x81, 0xa1]),
        // `a` with U+00AE, U+2010, U+2070 or U+FE10, which are seen.
        spec_name_typable(seq![b'a', 0xc2, 0xae]),
        spec_name_typable(seq![b'a', 0xe2, 0x80, 0x90]),
        spec_name_typable(seq![b'a', 0xe2, 0x81, 0xb0]),
        spec_name_typable(seq![b'a', 0xef, 0xb8, 0x90]),
{
    assert(spec_key_typable(seq![b'd', b'r', b'y', b'-', b'r', b'u', b'n'])) by (compute_only);
    assert(spec_key_typable(seq![b'7'])) by (compute_only);
    assert(spec_key_typable(seq![b'A', b'-'])) by (compute_only);
    assert(!spec_key_typable(Seq::empty())) by (compute_only);
    assert(!spec_key_typable(seq![b'-', b'a'])) by (compute_only);
    assert(!spec_key_typable(seq![b'a', b'_', b'b'])) by (compute_only);
    assert(!spec_key_typable(seq![b'a', b'=', b'b'])) by (compute_only);
    assert(!spec_key_typable(seq![b'a', b' ', b'b'])) by (compute_only);
    assert(!spec_key_typable(seq![0xc3, 0xa9])) by (compute_only);
    assert(spec_name_typable(seq![b'r', b'o', b'o', b'm', b's', b'-', b'a', b'd', b'd']))
        by (compute_only);
    assert(spec_name_typable(seq![b'a', b'/', b'b'])) by (compute_only);
    assert(spec_name_typable(seq![0xc3, 0xa9])) by (compute_only);
    assert(spec_name_typable(seq![b'-'])) by (compute_only);
    assert(spec_name_typable(seq![0xd0, 0xb0])) by (compute_only);
    assert(!spec_name_typable(Seq::empty())) by (compute_only);
    assert(!spec_name_typable(seq![b'/', b'a'])) by (compute_only);
    assert(!spec_name_typable(seq![b'a', b'@', b'b'])) by (compute_only);
    assert(!spec_name_typable(seq![b'a', b' ', b'b'])) by (compute_only);
    assert(!spec_name_typable(seq![b'a', 0x09])) by (compute_only);
    assert(!spec_name_typable(seq![b'a', 0x7f])) by (compute_only);
    assert(!spec_name_typable(seq![b'a', 0xc2, 0xa0])) by (compute_only);
    assert(!spec_name_typable(seq![b'a', 0xe2, 0x80, 0x8b])) by (compute_only);
    assert(!spec_name_typable(seq![b'a', 0xe3, 0x80, 0x80])) by (compute_only);
    assert(!spec_name_typable(seq![b'a', 0xc2, 0x85])) by (compute_only);
    assert(!spec_name_typable(seq![b'a', 0xc2, 0xad])) by (compute_only);
    assert(!spec_name_typable(seq![b'a', 0xd8, 0x9c])) by (compute_only);
    assert(!spec_name_typable(seq![b'a', 0xe1, 0xa0, 0x8e])) by (compute_only);
    assert(!spec_name_typable(seq![b'a', 0xe2, 0x80, 0x8d])) by (compute_only);
    assert(!spec_name_typable(seq![b'a', 0xe2, 0x80, 0xae])) by (compute_only);
    assert(!spec_name_typable(seq![b'a', 0xe2, 0x81, 0xa6])) by (compute_only);
    assert(!spec_name_typable(seq![b'a', 0xef, 0xb8, 0x8f])) by (compute_only);
    assert(!spec_name_typable(seq![b'a', 0xef, 0xbb, 0xbf])) by (compute_only);
    assert(!spec_name_typable(seq![b'a', 0xf3, 0xa0, 0x81, 0xa1])) by (compute_only);
    assert(spec_name_typable(seq![b'a', 0xc2, 0xae])) by (compute_only);
    assert(spec_name_typable(seq![b'a', 0xe2, 0x80, 0x90])) by (compute_only);
    assert(spec_name_typable(seq![b'a', 0xe2, 0x81, 0xb0])) by (compute_only);
    assert(spec_name_typable(seq![b'a', 0xef, 0xb8, 0x90])) by (compute_only);
}

} // verus!
