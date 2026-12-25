// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The commands bots describe in a room (D920, MSC4391): which are offered,
//! which one a name means, and which parameter each word behind it is for.
//!
//! Component 160 of [verification.md](../../../docs/verification.md),
//! properties BO-1 to BO-11. A bot command's optional parameters are flags,
//! which [`read`](crate::command::read) takes first; the rest of the draft, its
//! `rest`, is this module's. The shell asks:
//!
//! - [`kept`] once for each description: whether the command may be shown,
//!   and which of its parameters Kyubi knows how to fill;
//! - [`offered`] when a room's descriptions or members change;
//! - [`resolve`] for the command `/name` or `/name@bot` means;
//! - [`value_words`] and [`share`] for the values of the required parameters,
//!   and [`parameter_at`] for the one that a word belongs to;
//! - [`fit`] for the variant of a parameter's type a word is, and
//!   [`whole_number`] for whether it is an integer.
//!
//! A bot's strings are a stranger's. They stay in the shell, which gives each
//! bot, name and key a number of its own; the draft is the user's. Nothing
//! here is written to a log.
use vstd::prelude::*;

use crate::command::Span;
#[cfg(verus_only)]
use crate::command::{
    Holds, spec_boundary, spec_break, spec_close, spec_fits, spec_in_marks, spec_plain,
    spec_quoted, spec_span, spec_unquote, spec_word_end, spec_word_start,
};
use crate::composer::Mention;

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

/// BO-5. The parameter that the word `word` of `words` is for.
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

/// BO-7. Whether a word can be read as a kind.
pub open spec fn spec_reads(kind: Kind, word: WordFacts) -> bool {
    match kind {
        Kind::Literal { equal } => equal && !word.mentioned,
        Kind::Integer => word.integer && !word.mentioned,
        Kind::Boolean => word.boolean && !word.mentioned,
        Kind::ServerName => word.server_name && !word.mentioned,
        Kind::User => word.user,
        Kind::RoomAlias => word.room_alias,
        Kind::Room => word.room,
        Kind::Event => word.event,
        Kind::Text => true,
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
pub closed spec fn spec_has_key(parameters: Seq<ParameterFacts>, key: u64) -> bool
    decreases parameters.len(),
{
    parameters.len() > 0 && (parameters.last().key == key || spec_has_key(
        parameters.drop_last(),
        key,
    ))
}

/// BO-8. Which parameters are kept, by a walk over them that ends at the first
/// one a command must not have.
pub closed spec fn spec_kept(parameters: Seq<ParameterFacts>) -> Option<Seq<usize>>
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
                if last.default_fits {
                    Some(before.push((parameters.len() - 1) as usize))
                } else {
                    None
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

/// BO-9. Whether one of the descriptions in the list is of `command`.
pub closed spec fn spec_listed(
    described: Seq<Described>,
    list: Seq<usize>,
    command: BotCommand,
) -> bool
    decreases list.len(),
{
    list.len() > 0 && (described[list.last() as int].command == command || spec_listed(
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
            ==> described[i].command != described[at].command
}

/// BO-10. The first command from `at` on with this name, of this bot if one is
/// named.
pub closed spec fn spec_first_named(
    offered: Seq<BotCommand>,
    bot: Option<u64>,
    name: u64,
    at: int,
) -> Option<int>
    decreases offered.len() - at,
{
    if !(0 <= at < offered.len()) {
        None
    } else if spec_is_named(offered[at], bot, name) {
        Some(at)
    } else {
        spec_first_named(offered, bot, name, at + 1)
    }
}

/// BO-10. The first command from `at` on with this name that is not `bot`'s.
pub closed spec fn spec_first_of_another(
    offered: Seq<BotCommand>,
    bot: u64,
    name: u64,
    at: int,
) -> Option<int>
    decreases offered.len() - at,
{
    if !(0 <= at < offered.len()) {
        None
    } else if offered[at].name == name && offered[at].bot != bot {
        Some(at)
    } else {
        spec_first_of_another(offered, bot, name, at + 1)
    }
}

/// BO-10. What a name means.
pub closed spec fn spec_resolve(
    own: bool,
    bot: Option<u64>,
    name: u64,
    offered: Seq<BotCommand>,
) -> Resolved {
    if own && bot is None {
        Resolved::Own
    } else {
        match spec_first_named(offered, bot, name, 0) {
            None => Resolved::Unknown,
            Some(at) => if bot is None && spec_first_of_another(
                offered,
                offered[at].bot,
                name,
                at + 1,
            ) is Some {
                Resolved::Ambiguous
            } else {
                Resolved::Bot(at as usize)
            },
        }
    }
}

/// BO-10, in literal terms: a command has the name that was typed, and is the
/// bot's that was named, if one was.
pub open spec fn spec_is_named(command: BotCommand, bot: Option<u64>, name: u64) -> bool {
    command.name == name && (bot matches Some(bot) ==> command.bot == bot)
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

/// The largest integer Matrix's canonical JSON holds, 2^53 - 1. The smallest is
/// as far below zero.
pub const LARGEST_WHOLE: i64 = 9_007_199_254_740_991;

/// One variant of a parameter's type. A type that is no union has one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One fixed value.
    Literal {
        /// Whether the word is that value.
        equal: bool,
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
    /// Whether it was typed in quotation marks.
    pub quoted: bool,
    /// Whether it holds any part of a mention.
    pub mentioned: bool,
    /// Whether its text is a whole number ([`whole_number`]).
    pub integer: bool,
    /// Whether its text is a boolean.
    pub boolean: bool,
    /// Whether it is a user's mention, or its text a user ID.
    pub user: bool,
    /// Whether it is a room's mention with an alias, or its text one.
    pub room_alias: bool,
    /// Whether it names a room by its ID.
    pub room: bool,
    /// Whether it names an event.
    pub event: bool,
    /// Whether its text is a server name.
    pub server_name: bool,
}

/// What a description says of one parameter.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ParameterFacts {
    /// The shell's number for its key.
    pub key: u64,
    /// Whether the command does without it.
    pub optional: bool,
    /// Whether Kyubi knows its type.
    pub readable: bool,
    /// Whether it has no default, or one of its type. Of a parameter that is
    /// not `readable` this says nothing.
    pub default_fits: bool,
}

/// A command of a bot.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct BotCommand {
    /// The shell's number for the bot.
    pub bot: u64,
    /// The shell's number for the name as it is typed. Two names that are
    /// typed alike have one number.
    pub name: u64,
}

/// One description of a command in a room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Described {
    /// Whose command it is and what it is called.
    pub command: BotCommand,
    /// Whether the bot is joined to the room.
    pub joined: bool,
    /// Whether [`kept`] had an answer.
    pub usable: bool,
}

/// What a command's name means.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Resolved {
    /// The command of Kyubi or of one of its modules.
    Own,
    /// The bot's command at this place.
    Bot(usize),
    /// Commands of several bots: the user has to name one.
    Ambiguous,
    /// None.
    Unknown,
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
    Err(BrokenWords::Malformed)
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
    Err(Misfit::Missing { parameter: 0 })
}

/// Says which required parameter the word `word` of `words` is for, both
/// counted from 0. While the last word is being typed, `word` is `words - 1`.
///
/// BO-5: the parameter [`share`] gives the word to; and where the words do not
/// go round, the one it has if each takes one, or none for a word too many.
/// BO-11: no precondition and no panic.
pub fn parameter_at(word: usize, words: usize, parameters: &[Fill]) -> (r: Option<usize>)
    ensures
        match r {
            Some(at) => spec_parameter_at(word as int, words as int, parameters@) == Some(
                at as int,
            ),
            None => spec_parameter_at(word as int, words as int, parameters@) is None,
        },
        // BO-5. In plain terms.
        word >= words ==> r is None,
        r matches Some(at) ==> at < parameters@.len() && at <= word,
        word < words <= parameters@.len() ==> r == Some(word),
        // BO-5. In plain terms, for the word that is being typed: once every
        // parameter has a word, it is the last one's, or one too many.
        words > parameters@.len() && word == words - 1 ==> r == if parameters@.len() > 0 && (
        parameters@.last() is Text || exists|i: int|
            0 <= i < parameters@.len() && #[trigger] parameters@[i] is Many) {
            Some((parameters@.len() - 1) as usize)
        } else {
            None
        },
{
    None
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
    None
}

/// Says which variant of a parameter's type a word is, by its place in `kinds`.
///
/// BO-7: the literal it equals; else, for a word in quotation marks, text; else
/// a whole number, a boolean, a user, a room alias, a room, an event, a server
/// name, and text, the first of these that the word can be read as and the type
/// has. Of two alike the first listed counts. What a mention says is no
/// literal, number, boolean or server name. BO-11: no precondition and no
/// panic.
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
            ) < spec_order(kinds@[i], word.quoted) || kinds@[i] == kinds@[at as int] && at <= i,
        // BO-7. In plain terms: a literal, quotation marks and a mention.
        !word.mentioned && kinds@.contains(Kind::Literal { equal: true }) ==> (r matches Some(at)
            && kinds@[at as int] == (Kind::Literal { equal: true })),
        word.quoted && !kinds@.contains(Kind::Literal { equal: true }) && kinds@.contains(
            Kind::Text,
        ) ==> (r matches Some(at) && kinds@[at as int] is Text),
        word.mentioned ==> (r matches Some(at) ==> !(kinds@[at as int] is Literal
            || kinds@[at as int] is Integer || kinds@[at as int] is Boolean
            || kinds@[at as int] is ServerName)),
{
    None
}

/// Says whether a command may be shown, and gives the places of the parameters
/// that Kyubi fills, in their order.
///
/// BO-8: none where two parameters have one key, where a required one has a type
/// Kyubi does not know, or where a default is not of its parameter's type. An
/// optional parameter of a type Kyubi does not know is left out. BO-11: no
/// precondition and no panic.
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
            list@.contains(i) <==> i < parameters@.len() && parameters@[i as int].readable,
{
    None
}

/// Gives the places of the descriptions that are offered, in their order.
///
/// BO-9: each command of a bot that is in the room, if it is usable, by its
/// first such description. BO-11: no precondition and no panic.
pub fn offered(described: &[Described]) -> (list: Vec<usize>)
    ensures
        list@ == spec_offered(described@),
        // BO-9. In plain terms.
        spec_rising(list@),
        forall|i: usize| #[trigger] list@.contains(i) <==> spec_is_offered(described@, i as int),
{
    Vec::new()
}

/// Says which command a name means. `own` is whether Kyubi or one of its
/// modules has a command of that name, whether it can be used here or not.
/// `bot` is the bot named behind it: one that the shell does not know gets a
/// number that no command has, and never `None`.
///
/// BO-10: without a bot, Kyubi's own command wherever there is one, else the
/// bot command of that name, unless two bots have one. With a bot, that bot's,
/// and never Kyubi's. Where one bot has two, the first. BO-11: no precondition
/// and no panic.
pub fn resolve(own: bool, bot: Option<u64>, name: u64, offered: &[BotCommand]) -> (r: Resolved)
    ensures
        r == spec_resolve(own, bot, name, offered@),
        // BO-10. In plain terms, one clause for each answer.
        r is Own <==> own && bot is None,
        r is Ambiguous <==> !own && bot is None && exists|i: int, j: int|
            0 <= i < j < offered@.len() && (#[trigger] offered@[i]).name == name && (
            #[trigger] offered@[j]).name == name && offered@[i].bot != offered@[j].bot,
        r is Unknown <==> !(own && bot is None) && forall|i: int|
            0 <= i < offered@.len() ==> !spec_is_named(#[trigger] offered@[i], bot, name),
        r matches Resolved::Bot(at) ==> at < offered@.len() && spec_is_named(
            offered@[at as int],
            bot,
            name,
        ) && forall|i: int| 0 <= i < at ==> !spec_is_named(#[trigger] offered@[i], bot, name),
{
    Resolved::Unknown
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

/// BO-5. What the hint says of a word is what running does with it: the word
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
                    Kind::Literal { equal: false },
                    Kind::Literal { equal: true },
                    Kind::Literal { equal: true },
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
                Kind::Literal { equal: false },
                Kind::Literal { equal: true },
                Kind::Literal { equal: true },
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
            };
            let odd = ParameterFacts {
                key: 2,
                optional: true,
                readable: false,
                default_fits: false,
            };
            let reason = ParameterFacts {
                key: 3,
                optional: true,
                readable: true,
                default_fits: true,
            };
            &&& spec_kept(seq![room, odd, reason]) == Some(seq![0usize, 2usize])
            &&& spec_kept(seq![room, ParameterFacts { optional: false, ..odd }]) is None
            &&& spec_kept(
                seq![room, ParameterFacts { default_fits: false, ..reason }],
            ) is None
            // One key twice hides the command, also where one is left out.
            &&& spec_kept(seq![room, ParameterFacts { key: 1, ..odd }]) is None
            &&& spec_kept(Seq::empty()) == Some(Seq::<usize>::empty())
        }),
{
    assert(({
        let room = ParameterFacts { key: 1, optional: false, readable: true, default_fits: true };
        let odd = ParameterFacts { key: 2, optional: true, readable: false, default_fits: false };
        let reason = ParameterFacts { key: 3, optional: true, readable: true, default_fits: true };
        &&& spec_kept(seq![room, odd, reason]) == Some(seq![0usize, 2usize])
        &&& spec_kept(seq![room, ParameterFacts { optional: false, ..odd }]) is None
        &&& spec_kept(seq![room, ParameterFacts { default_fits: false, ..reason }]) is None
        &&& spec_kept(seq![room, ParameterFacts { key: 1, ..odd }]) is None
        &&& spec_kept(Seq::empty()) == Some(Seq::<usize>::empty())
    })) by (compute_only);
}

/// BO-9, in values: a bot that left, a command that is hidden, one described
/// twice, and one of the same name by another bot.
pub proof fn lemma_bo9_offered_in_values()
    ensures
        ({
            let mine = BotCommand { bot: 1, name: 7 };
            let other = BotCommand { bot: 2, name: 7 };
            spec_offered(
                seq![
                    Described { command: mine, joined: false, usable: true },
                    Described { command: mine, joined: true, usable: false },
                    Described { command: mine, joined: true, usable: true },
                    Described { command: other, joined: true, usable: true },
                    Described { command: mine, joined: true, usable: true },
                    Described {
                        command: BotCommand { bot: 1, name: 8 },
                        joined: true,
                        usable: true,
                    },
                ],
            ) == seq![2usize, 3usize, 5usize]
        }),
{
    assert(({
        let mine = BotCommand { bot: 1, name: 7 };
        let other = BotCommand { bot: 2, name: 7 };
        spec_offered(
            seq![
                Described { command: mine, joined: false, usable: true },
                Described { command: mine, joined: true, usable: false },
                Described { command: mine, joined: true, usable: true },
                Described { command: other, joined: true, usable: true },
                Described { command: mine, joined: true, usable: true },
                Described { command: BotCommand { bot: 1, name: 8 }, joined: true, usable: true },
            ],
        ) == seq![2usize, 3usize, 5usize]
    })) by (compute_only);
}

/// BO-10. No bot takes a name of Kyubi's own, whatever the bots of the room
/// describe; and every command that is offered can be run by naming its bot,
/// whatever Kyubi and other bots call theirs.
pub proof fn lemma_bo10_no_bot_stands_in_the_way(own: bool, offered: Seq<BotCommand>, at: int)
    requires
        0 <= at < offered.len() <= usize::MAX,
        forall|i: int| 0 <= i < at ==> #[trigger] offered[i] != offered[at],
    ensures
        spec_resolve(true, None, offered[at].name, offered) is Own,
        spec_resolve(own, Some(offered[at].bot), offered[at].name, offered) == Resolved::Bot(
            at as usize,
        ),
{
}

/// BO-10, in values: bot 1 has the names 7 and 8, bot 2 has 7, and bot 3 has 9
/// twice.
pub proof fn lemma_bo10_names_in_values()
    ensures
        ({
            let offered = seq![
                BotCommand { bot: 1, name: 7 },
                BotCommand { bot: 2, name: 7 },
                BotCommand { bot: 1, name: 8 },
                BotCommand { bot: 3, name: 9 },
                BotCommand { bot: 3, name: 9 },
            ];
            &&& spec_resolve(false, None, 7, offered) is Ambiguous
            &&& spec_resolve(false, Some(2), 7, offered) == Resolved::Bot(1)
            &&& spec_resolve(false, None, 8, offered) == Resolved::Bot(2)
            &&& spec_resolve(false, None, 9, offered) == Resolved::Bot(3)
            &&& spec_resolve(false, None, 6, offered) is Unknown
            &&& spec_resolve(false, Some(2), 8, offered) is Unknown
            &&& spec_resolve(true, None, 7, offered) is Own
            &&& spec_resolve(true, Some(1), 7, offered) == Resolved::Bot(0)
            &&& spec_resolve(true, Some(4), 7, offered) is Unknown
        }),
{
    assert(({
        let offered = seq![
            BotCommand { bot: 1, name: 7 },
            BotCommand { bot: 2, name: 7 },
            BotCommand { bot: 1, name: 8 },
            BotCommand { bot: 3, name: 9 },
            BotCommand { bot: 3, name: 9 },
        ];
        &&& spec_resolve(false, None, 7, offered) is Ambiguous
        &&& spec_resolve(false, Some(2), 7, offered) == Resolved::Bot(1)
        &&& spec_resolve(false, None, 8, offered) == Resolved::Bot(2)
        &&& spec_resolve(false, None, 9, offered) == Resolved::Bot(3)
        &&& spec_resolve(false, None, 6, offered) is Unknown
        &&& spec_resolve(false, Some(2), 8, offered) is Unknown
        &&& spec_resolve(true, None, 7, offered) is Own
        &&& spec_resolve(true, Some(1), 7, offered) == Resolved::Bot(0)
        &&& spec_resolve(true, Some(4), 7, offered) is Unknown
    })) by (compute_only);
}

} // verus!
