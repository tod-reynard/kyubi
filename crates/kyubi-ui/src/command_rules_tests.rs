// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::command` (component 114 of
//! verification.md, CL-1 to CL-22; D77), kept in the shell that calls it
//! because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by neither Verus role, from D460 to D462, the prose of CL-1 to
//! CL-22, the comments of the public types and the signatures, without
//! reading the specification functions, the contracts or the bodies. Seen by
//! accident: the last lines of a function that tells users, rooms and bare
//! names apart, one line of `place_at`'s contract that only names its
//! specification function, and the comments on the fields of the reader's
//! state. No model here was written from them.
//!
//! [`Draft::read`] is a second reader of the command language. It goes over
//! the draft as a row of characters, each of which knows the mention it
//! stands in, where the core goes over bytes. [`Draft::place`] reads the
//! draft cut at the caret and says what its last word is. The patterns are
//! compared with a regular expression, and whom a word names with ruma's
//! parsers. `getopt_long` cannot be called without unsafe code, so what it
//! says of some commands is written down in [`GETOPT`].
//!
//! Where the prose is silent the test takes the core's answer, and a comment
//! that starts with "Silent" says so.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use kyubi_core::command::{
    Arguments, Flag, Follows, Holds, MistakeKind, Place, Span, Table, Takes, Target, behind_space,
    matches_pattern, names_everybody, near, place_at, read, target, unquote,
};
use kyubi_core::composer::{Draft as Split, Mention, split_draft};
use kyubi_core::ids::{RoomAlias, RoomId, UserId};
use matrix_sdk::ruma;
use proptest::prelude::*;
use proptest::sample::{Index, select};
use proptest::test_runner::TestRunner;
use syntect::parsing::Regex;

// The tests' own terms, which can be printed.

/// What a flag takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Value {
    No,
    One,
    Many,
}

#[derive(Clone, Debug)]
struct OwnFlag {
    long: &'static str,
    short: Option<char>,
    value: Value,
}

/// The least and the most arguments.
type Number = (usize, Option<usize>);

#[derive(Clone, Copy, Debug)]
enum Wants {
    Nobody,
    People(Number),
    Rooms(Number),
}

#[derive(Clone, Copy, Debug)]
enum Then {
    Nothing,
    Message(bool),
    Reason(bool, Option<usize>),
}

#[derive(Clone, Debug)]
struct Own {
    flags: Vec<OwnFlag>,
    wants: Wants,
    then: Then,
}

/// What a stretch of the draft holds of its mentions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    Text,
    Mention(usize),
    Mixed,
}

type Stretch = (usize, usize, Held);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wrong {
    Unknown,
    Ambiguous,
    MissingValue(usize),
    Unwanted(usize),
    Repeated(usize),
    Dash(usize),
    Unclosed(usize),
    BehindQuote(usize),
    FlagInReason,
    ReasonTwice(usize),
    TooMany,
    NoPlace,
    MissingArguments,
    MissingMessage,
    MissingReason,
    Malformed,
}

impl Wrong {
    fn name(self) -> &'static str {
        match self {
            Wrong::Unknown => "unknown flag",
            Wrong::Ambiguous => "ambiguous flag",
            Wrong::MissingValue(_) => "missing value",
            Wrong::Unwanted(_) => "unwanted value",
            Wrong::Repeated(_) => "repeated flag",
            Wrong::Dash(_) => "value with a dash",
            Wrong::Unclosed(_) => "open quotation",
            Wrong::BehindQuote(_) => "text behind a quotation",
            Wrong::FlagInReason => "flag in the reason",
            Wrong::ReasonTwice(_) => "reason twice",
            Wrong::TooMany => "too many arguments",
            Wrong::NoPlace => "no place",
            Wrong::MissingArguments => "missing arguments",
            Wrong::MissingMessage => "missing message",
            Wrong::MissingReason => "missing reason",
            Wrong::Malformed => "malformed",
        }
    }
}

/// Every name [`Wrong::name`] gives but `malformed`, which no draft of the
/// text field causes.
const MISTAKES: [&str; 15] = [
    "unknown flag",
    "ambiguous flag",
    "missing value",
    "unwanted value",
    "repeated flag",
    "value with a dash",
    "open quotation",
    "text behind a quotation",
    "flag in the reason",
    "reason twice",
    "too many arguments",
    "no place",
    "missing arguments",
    "missing message",
    "missing reason",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Got {
    flags: Vec<(usize, Option<Stretch>)>,
    args: Vec<Stretch>,
    rest: Option<usize>,
}

type Answer = Result<Got, (Wrong, Stretch)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spot {
    Nothing,
    Flag(usize),
    Value(usize, usize),
    Argument(usize),
    Between(bool),
    Rest(usize),
}

impl Spot {
    fn name(self) -> &'static str {
        match self {
            Spot::Nothing => "nothing",
            Spot::Flag(_) => "a flag",
            Spot::Value(..) => "a value",
            Spot::Argument(_) => "an argument",
            Spot::Between(true) => "between, an argument may follow",
            Spot::Between(false) => "between, no argument may follow",
            Spot::Rest(_) => "the rest",
        }
    }
}

/// The text from one offset to another, neither inside a character (CL-10).
fn part(text: &str, start: usize, end: usize) -> &str {
    text.get(start..end)
        .expect("two offsets between characters")
}

/// How often each kind of answer was seen, so that a test that never sees
/// one fails.
#[derive(Default)]
struct Tally(RefCell<BTreeMap<&'static str, usize>>);

impl Tally {
    fn count(&self, kind: &'static str) {
        *self.0.borrow_mut().entry(kind).or_default() += 1;
    }

    fn saw(&self, kinds: &[&'static str]) {
        let seen = self.0.borrow();
        for kind in kinds {
            assert!(seen.contains_key(kind), "never seen: {kind}, of {seen:?}");
        }
    }
}

/// Runs `check` on `cases` random values.
fn random<S: Strategy>(
    cases: u32,
    strategy: S,
    check: impl Fn(S::Value) -> Result<(), TestCaseError>,
) {
    if let Err(error) = TestRunner::new(ProptestConfig::with_cases(cases)).run(&strategy, check) {
        panic!("{error}");
    }
}

// The core, asked and answered in those terms.

fn stretch(span: Span) -> Stretch {
    let held = match span.holds {
        Holds::Text => Held::Text,
        Holds::Mention(which) => Held::Mention(which),
        Holds::Mixed => Held::Mixed,
    };
    (span.start, span.end, held)
}

fn span((start, end, held): Stretch) -> Span {
    let holds = match held {
        Held::Text => Holds::Text,
        Held::Mention(which) => Holds::Mention(which),
        Held::Mixed => Holds::Mixed,
    };
    Span { start, end, holds }
}

fn wrong(kind: MistakeKind) -> Wrong {
    match kind {
        MistakeKind::UnknownFlag => Wrong::Unknown,
        MistakeKind::AmbiguousFlag => Wrong::Ambiguous,
        MistakeKind::MissingValue { flag } => Wrong::MissingValue(flag),
        MistakeKind::UnwantedValue { flag } => Wrong::Unwanted(flag),
        MistakeKind::RepeatedFlag { flag } => Wrong::Repeated(flag),
        MistakeKind::DashValue { flag } => Wrong::Dash(flag),
        MistakeKind::UnclosedQuote { flag } => Wrong::Unclosed(flag),
        MistakeKind::TextBehindQuote { flag } => Wrong::BehindQuote(flag),
        MistakeKind::FlagInReason => Wrong::FlagInReason,
        MistakeKind::ReasonTwice { flag } => Wrong::ReasonTwice(flag),
        MistakeKind::TooMany => Wrong::TooMany,
        MistakeKind::NoPlace => Wrong::NoPlace,
        MistakeKind::MissingArguments => Wrong::MissingArguments,
        MistakeKind::MissingMessage => Wrong::MissingMessage,
        MistakeKind::MissingReason => Wrong::MissingReason,
        MistakeKind::Malformed => Wrong::Malformed,
    }
}

fn mention_list(ranges: &[(usize, usize)]) -> Vec<Mention> {
    ranges
        .iter()
        .map(|&(start, end)| Mention { start, end })
        .collect()
}

impl Own {
    /// Asks the core about this table.
    fn ask<T>(&self, question: impl FnOnce(&Table<'_>) -> T) -> T {
        let flags: Vec<Flag<'_>> = self
            .flags
            .iter()
            .map(|flag| Flag {
                long: flag.long.as_bytes(),
                short: flag.short.and_then(|c| u8::try_from(c).ok()),
                takes: match flag.value {
                    Value::No => Takes::Nothing,
                    Value::One => Takes::One,
                    Value::Many => Takes::Many,
                },
            })
            .collect();
        question(&Table {
            flags: &flags,
            arguments: match self.wants {
                Wants::Nobody => Arguments::None,
                Wants::People((least, most)) => Arguments::People { least, most },
                Wants::Rooms((least, most)) => Arguments::Rooms { least, most },
            },
            follows: match self.then {
                Then::Nothing => Follows::Nothing,
                Then::Message(needed) => Follows::Message { needed },
                Then::Reason(needed, flag) => Follows::Reason { needed, flag },
            },
        })
    }

    fn core_reads(&self, text: &[u8], from: usize, mentions: &[(usize, usize)]) -> Answer {
        match self.ask(|table| read(table, text, from, &mention_list(mentions))) {
            Ok(reading) => Ok(Got {
                flags: reading
                    .flags
                    .iter()
                    .map(|given| (given.flag, given.value.map(stretch)))
                    .collect(),
                args: reading.args.iter().copied().map(stretch).collect(),
                rest: reading.rest,
            }),
            Err(mistake) => Err((wrong(mistake.kind), stretch(mistake.span))),
        }
    }

    fn core_places(
        &self,
        text: &[u8],
        from: usize,
        mentions: &[(usize, usize)],
        caret: usize,
    ) -> (Spot, Vec<usize>) {
        let spot = self.ask(|table| place_at(table, text, from, &mention_list(mentions), caret));
        let place = match spot.place {
            Place::Nothing => Spot::Nothing,
            Place::Flag { start } => Spot::Flag(start),
            Place::Value { flag, start } => Spot::Value(flag, start),
            Place::Argument { start } => Spot::Argument(start),
            Place::Between { argument } => Spot::Between(argument),
            Place::Rest { start } => Spot::Rest(start),
        };
        (place, spot.open)
    }

    /// Whether the command reads neither flags nor arguments (D460: "A
    /// command that has no flags and no arguments, such as `/me`, reads
    /// none").
    fn takes_a_message_alone(&self) -> bool {
        self.flags.is_empty()
            && matches!(self.wants, Wants::Nobody)
            && matches!(self.then, Then::Message(_))
    }

    /// How many arguments the command cannot do without, and may have.
    fn number(&self) -> Number {
        match self.wants {
            Wants::Nobody => (0, Some(0)),
            Wants::People(number) | Wants::Rooms(number) => number,
        }
    }

    /// CL-6: "the sign of the command's arguments, `@` for people and `#` or
    /// `!` for rooms".
    fn is_sign(&self, c: char) -> bool {
        match self.wants {
            Wants::Nobody => false,
            Wants::People(_) => c == '@',
            Wants::Rooms(_) => c == '#' || c == '!',
        }
    }

    /// CL-2: the flag with that name, or else the only one whose name begins
    /// so, among the names that can be typed. Of two with one name the first
    /// counts. Cut short, such a name is no longer "the only one that starts
    /// so" (D460), so it is ambiguous.
    fn by_name(&self, typed: &str) -> Result<usize, Wrong> {
        let mut names: Vec<(usize, &str)> = Vec::new();
        for (at, flag) in self.flags.iter().enumerate() {
            let can_be_typed = !flag.long.is_empty()
                && !flag.long.starts_with('-')
                && !flag.long.contains(['=', ' ', '\t', '\n', '\r']);
            if can_be_typed {
                names.push((at, flag.long));
            }
        }
        if let Some(&(at, _)) = names.iter().find(|&&(_, name)| name == typed) {
            return Ok(at);
        }
        names.retain(|(_, name)| !typed.is_empty() && name.starts_with(typed));
        match names[..] {
            [] => Err(Wrong::Unknown),
            [(at, _)] => Ok(at),
            _ => Err(Wrong::Ambiguous),
        }
    }

    /// CL-3: a letter of ASCII, and the first flag that has it.
    fn by_letter(&self, typed: char) -> Option<usize> {
        typed
            .is_ascii_alphabetic()
            .then(|| self.flags.iter().position(|flag| flag.short == Some(typed)))
            .flatten()
    }

    /// CL-13: the flags "not given before the caret's word, and those that
    /// may be given any number of times, as far as they can be typed".
    fn open(&self, given: &[(usize, Option<Stretch>)]) -> Vec<usize> {
        (0..self.flags.len())
            .filter(|&at| {
                let free = self.flags[at].value == Value::Many
                    || given.iter().all(|&(which, _)| which != at);
                self.can_be_typed(at) && free
            })
            .collect()
    }

    /// Whether a flag's name or its letter finds that flag.
    fn can_be_typed(&self, at: usize) -> bool {
        let flag = &self.flags[at];
        self.by_name(flag.long) == Ok(at)
            || flag.short.is_some_and(|c| self.by_letter(c) == Some(at))
    }
}

// The second reader.

/// SL-3's white space, the only one that parts words (CL-1).
fn parts_words(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

/// CL-8's white space that parts no words.
const OTHER_SPACES: [char; 22] = [
    '\u{b}', '\u{c}', '\u{a0}', '\u{1680}', '\u{2000}', '\u{2001}', '\u{2002}', '\u{2003}',
    '\u{2004}', '\u{2005}', '\u{2006}', '\u{2007}', '\u{2008}', '\u{2009}', '\u{200a}', '\u{200b}',
    '\u{2028}', '\u{2029}', '\u{202f}', '\u{205f}', '\u{3000}', '\u{feff}',
];

/// CL-8's dashes that a keyboard or a web page made longer.
const LONGER_DASHES: [char; 7] = [
    '\u{2010}', '\u{2011}', '\u{2012}', '\u{2013}', '\u{2014}', '\u{2015}', '\u{2212}',
];

/// One character of the draft.
#[derive(Clone, Copy, Debug)]
struct Sign {
    /// Its offset in bytes.
    at: usize,
    c: char,
    /// The mention it stands in.
    mention: Option<usize>,
}

impl Sign {
    /// Whether this is `c`, typed and not a part of a mention.
    fn is(self, c: char) -> bool {
        self.mention.is_none() && self.c == c
    }

    fn parts(self) -> bool {
        self.mention.is_none() && parts_words(self.c)
    }
}

/// The text behind a command's name, up to the end of the draft or to the
/// caret.
struct Draft<'a> {
    table: &'a Own,
    signs: Vec<Sign>,
    /// The mentions that end in it.
    mentions: Vec<(usize, usize)>,
    /// Its end in bytes.
    end: usize,
}

/// What stands last in the draft, for the caret behind it.
#[derive(Clone, Copy, Debug)]
enum Last {
    /// White space, or nothing at all.
    Space,
    /// A flag that has no value yet. It starts here, and a mention may touch
    /// its name.
    Flag { start: usize, mention: bool },
    /// Anything else.
    Word(Spot),
}

/// What the second reader made of a draft.
struct Heard {
    got: Got,
    /// Whether `--` ended the flags and the arguments.
    ended: bool,
    mistake: Option<(Wrong, Stretch)>,
    /// How many flags were given before the last word.
    before: usize,
    last: Last,
    /// Whether the last word gives a flag, which takes one value and has it, a
    /// second one: the `-rb` of `-ra -rb`.
    second_value: bool,
}

impl<'a> Draft<'a> {
    fn new(
        table: &'a Own,
        text: &str,
        from: usize,
        mentions: &[(usize, usize)],
        end: usize,
    ) -> Self {
        let signs = part(text, from, end)
            .char_indices()
            .map(|(at, c)| {
                let at = from + at;
                Sign {
                    at,
                    c,
                    mention: mentions.iter().position(|&(s, e)| s <= at && at < e),
                }
            })
            .collect();
        Draft {
            table,
            signs,
            mentions: mentions.to_vec(),
            end,
        }
    }

    /// The offset of a place in the row of characters.
    fn offset(&self, place: usize) -> usize {
        self.signs.get(place).map_or(self.end, |sign| sign.at)
    }

    /// CL-10: from one place to another, and what that holds of the mentions.
    fn stretch(&self, start: usize, end: usize) -> Stretch {
        let (from, to) = (self.offset(start), self.offset(end));
        let held = if let Some(which) = self.mentions.iter().position(|&m| m == (from, to)) {
            Held::Mention(which)
        } else if self.signs[start..end].iter().any(|s| s.mention.is_some()) {
            Held::Mixed
        } else {
            Held::Text
        };
        (from, to, held)
    }

    /// The first place from `place` on that white space does not hold.
    fn skip(&self, place: usize) -> usize {
        let behind = &self.signs[place..];
        place + behind.iter().take_while(|sign| sign.parts()).count()
    }

    /// CL-1: the end of the word that `place` stands in.
    fn word_end(&self, place: usize) -> usize {
        let behind = &self.signs[place..];
        place + behind.iter().take_while(|sign| !sign.parts()).count()
    }

    /// CL-5: the closing mark of the quotation that starts here. `\` before
    /// that mark or another `\` stands for it. A mark in a mention is an
    /// ordinary character, and so is a backslash in one.
    fn closing(&self, open: usize) -> Option<usize> {
        let mark = self.signs[open].c;
        let mut place = open + 1;
        while let Some(&sign) = self.signs.get(place) {
            if sign.is(mark) {
                return Some(place);
            }
            let next = self.signs.get(place + 1);
            let escapes = sign.is('\\') && next.is_some_and(|n| n.is(mark) || n.is('\\'));
            place += if escapes { 2 } else { 1 };
        }
        None
    }

    fn is_mark(&self, place: usize) -> bool {
        (self.signs.get(place)).is_some_and(|sign| sign.is('"') || sign.is('\''))
    }

    /// CL-8: "`--`, a `-` and a letter, or a dash made longer (U+2010 to
    /// U+2015, U+2212) with a letter of ASCII, a `-` or another such dash
    /// right behind it". A mention is no dash, but what stands behind a dash
    /// is judged as it looks, in a mention too.
    fn looks_like_a_flag(&self, place: usize) -> bool {
        let (Some(dash), Some(next)) = (self.signs.get(place), self.signs.get(place + 1)) else {
            return false;
        };
        let letter = next.c.is_ascii_alphabetic() || next.c == '-';
        dash.mention.is_none()
            && (dash.c == '-' && letter
                || LONGER_DASHES.contains(&dash.c) && (letter || LONGER_DASHES.contains(&next.c)))
    }

    /// CL-8: the first place in the word that looks like a flag, at its start
    /// where that counts, or right behind white space that parts no words.
    fn hidden_flag(&self, start: usize, end: usize, at_start: bool) -> Option<usize> {
        (start..end).find(|&place| {
            let behind = if place == start {
                at_start
            } else {
                // Silent: such white space at a mention's end counts too.
                OTHER_SPACES.contains(&self.signs[place - 1].c)
            };
            behind && self.looks_like_a_flag(place)
        })
    }

    /// CL-8: the first word of the reason, or part of one, that looks like a
    /// flag. A closed quotation that ends with its word is text.
    fn flag_in_reason(&self, mut place: usize) -> Option<(usize, usize)> {
        loop {
            place = self.skip(place);
            if place == self.signs.len() {
                return None;
            }
            if self.is_mark(place)
                && let Some(close) = self.closing(place)
                && self.signs.get(close + 1).is_none_or(|sign| sign.parts())
            {
                place = close + 1;
                continue;
            }
            let end = self.word_end(place);
            if let Some(flag) = self.hidden_flag(place, end, true) {
                return Some((flag, end));
            }
            place = end;
        }
    }

    /// CL-4, CL-5 and CL-8: the end of a value that starts here.
    fn value(&self, flag: usize, start: usize, own_word: bool) -> Result<usize, (Wrong, Stretch)> {
        if self.is_mark(start) {
            let Some(close) = self.closing(start) else {
                let open = self.stretch(start, self.signs.len());
                return Err((Wrong::Unclosed(flag), open));
            };
            let end = self.word_end(close + 1);
            if end > close + 1 {
                return Err((Wrong::BehindQuote(flag), self.stretch(close + 1, end)));
            }
            return Ok(close + 1);
        }
        let end = self.word_end(start);
        // D460: "a value in a word of its own that starts with a `-`", a
        // number included.
        let dash = (own_word && self.signs[start].is('-'))
            .then_some(start)
            .or_else(|| self.hidden_flag(start, end, own_word));
        match dash {
            Some(dash) => Err((Wrong::Dash(flag), self.stretch(dash, end))),
            None => Ok(end),
        }
    }

    /// Reads the draft from the left up to its end or the first mistake.
    fn hear(&self) -> Heard {
        let mut heard = Heard {
            got: Got::default(),
            ended: false,
            mistake: None,
            before: 0,
            last: Last::Space,
            second_value: false,
        };
        heard.mistake = self.words(&mut heard).err();
        heard
    }

    fn words(&self, heard: &mut Heard) -> Result<(), (Wrong, Stretch)> {
        let all = self.signs.len();
        let mut place = 0;
        loop {
            place = self.skip(place);
            heard.before = heard.got.flags.len();
            heard.last = Last::Space;
            if place == all {
                return Ok(());
            }
            let end = self.word_end(place);
            let first = self.signs[place];
            let second = self.signs[place + 1..end].first().copied();
            if !heard.ended && !self.table.takes_a_message_alone() {
                if first.is('-') && second.is_some_and(|s| s.is('-')) {
                    if end == place + 2 {
                        // Two dashes at the caret may become a flag.
                        heard.ended = end < all;
                        if end == all {
                            heard.last = Last::Flag {
                                start: first.at,
                                mention: false,
                            };
                        }
                        place = end;
                    } else {
                        place = self.long_flag(heard, place, end)?;
                    }
                    if place == all {
                        return Ok(());
                    }
                    continue;
                }
                // CL-3: "a `-` with a second byte that is neither white space
                // nor a digit". A mention is no digit.
                if first.is('-')
                    && second.is_some_and(|s| s.mention.is_some() || !s.c.is_ascii_digit())
                {
                    place = self.short_flags(heard, place, end)?;
                    if place == all {
                        return Ok(());
                    }
                    continue;
                }
                if self.table.is_sign(first.c) {
                    if (self.table.number().1).is_some_and(|most| heard.got.args.len() >= most) {
                        heard.last = Last::Word(Spot::Nothing);
                        return Err((Wrong::TooMany, self.stretch(place, end)));
                    }
                    heard.got.args.push(self.stretch(place, end));
                    if end == all {
                        heard.last = Last::Word(Spot::Argument(first.at));
                        return Ok(());
                    }
                    place = end;
                    continue;
                }
            }
            return self.rest(heard, place, end);
        }
    }

    /// CL-7 and CL-8: the message or the reason starts with this word.
    fn rest(&self, heard: &mut Heard, place: usize, end: usize) -> Result<(), (Wrong, Stretch)> {
        let first = self.signs[place];
        let alone = first.is('-') && place + 1 == self.signs.len();
        if alone && !heard.ended && !self.table.takes_a_message_alone() {
            heard.last = Last::Flag {
                start: first.at,
                mention: false,
            };
        } else if matches!(self.table.then, Then::Nothing) {
            heard.last = Last::Word(Spot::Nothing);
        } else {
            heard.last = Last::Word(Spot::Rest(first.at));
        }
        match self.table.then {
            Then::Nothing => return Err((Wrong::NoPlace, self.stretch(place, end))),
            Then::Message(_) => {}
            Then::Reason(_, by) => {
                if let Some(flag) = by
                    && heard.got.flags.iter().any(|&(given, _)| given == flag)
                {
                    let reason = self.stretch(place, self.signs.len());
                    return Err((Wrong::ReasonTwice(flag), reason));
                }
                if !heard.ended
                    && let Some((flag, end)) = self.flag_in_reason(place)
                {
                    return Err((Wrong::FlagInReason, self.stretch(flag, end)));
                }
            }
        }
        heard.got.rest = Some(first.at);
        Ok(())
    }

    /// CL-2 and CL-4: `--name`, `--name=value` and `--name value`. Answers
    /// the place behind it.
    fn long_flag(
        &self,
        heard: &mut Heard,
        start: usize,
        end: usize,
    ) -> Result<usize, (Wrong, Stretch)> {
        let name = &self.signs[start + 2..end];
        let equals = name.iter().position(|sign| sign.is('='));
        let name = &name[..equals.unwrap_or(name.len())];
        let name_end = start + 2 + name.len();
        let mention = name.iter().any(|sign| sign.mention.is_some());
        heard.last = if name_end == self.signs.len() {
            Last::Flag {
                start: self.offset(start),
                mention,
            }
        } else {
            Last::Word(Spot::Nothing)
        };
        let typed = self.stretch(start, name_end);
        let flag = if mention {
            Err(Wrong::Unknown)
        } else {
            let name: String = name.iter().map(|sign| sign.c).collect();
            self.table.by_name(&name)
        };
        let flag = flag.map_err(|kind| (kind, typed))?;
        if self.table.flags[flag].value == Value::No {
            if equals.is_some() {
                return Err((Wrong::Unwanted(flag), typed));
            }
            heard.got.flags.push((flag, None));
            return Ok(name_end);
        }
        self.given(heard, flag, typed, equals.map(|_| name_end + 1), name_end)
    }

    /// CL-3 and CL-4: `-abc`, `-rvalue` and `-r value`. Answers the place
    /// behind it.
    fn short_flags(
        &self,
        heard: &mut Heard,
        start: usize,
        end: usize,
    ) -> Result<usize, (Wrong, Stretch)> {
        for place in start + 1..end {
            let sign = self.signs[place];
            let at_caret = end == self.signs.len();
            let mention = self.signs[start..end].iter().any(|s| s.mention.is_some());
            heard.last = if at_caret {
                Last::Flag {
                    start: self.offset(start),
                    mention,
                }
            } else {
                Last::Word(Spot::Nothing)
            };
            if sign.mention.is_some() {
                return Err((Wrong::Unknown, self.stretch(place, end)));
            }
            let letter = self.stretch(place, place + 1);
            let Some(flag) = self.table.by_letter(sign.c) else {
                // Silent: a letter that no flag has is a flag still being
                // typed at the caret, as an unknown name is, but with a `=`
                // behind it the flag is typed and the mistake made.
                if self.signs[place..end].iter().any(|sign| sign.is('=')) {
                    heard.last = Last::Word(Spot::Nothing);
                }
                return Err((Wrong::Unknown, letter));
            };
            if self.table.flags[flag].value == Value::No {
                heard.got.flags.push((flag, None));
                continue;
            }
            let attached = (place + 1 < end).then_some(place + 1);
            return self.given(heard, flag, letter, attached, place + 1);
        }
        Ok(end)
    }

    /// CL-4 and CL-8: a flag that takes a value, which stands at `attached`
    /// or is the word behind `behind`.
    fn given(
        &self,
        heard: &mut Heard,
        flag: usize,
        typed: Stretch,
        attached: Option<usize>,
        behind: usize,
    ) -> Result<usize, (Wrong, Stretch)> {
        let all = self.signs.len();
        let start = attached.unwrap_or_else(|| self.skip(behind));
        let twice = heard.got.flags.iter().any(|&(given, _)| given == flag);
        if self.table.flags[flag].value == Value::One && twice {
            // With its value begun, the name is typed and the mistake made.
            if attached.is_some() {
                heard.last = Last::Word(Spot::Nothing);
                heard.second_value = true;
            }
            return Err((Wrong::Repeated(flag), typed));
        }
        if attached.is_none() && start == all {
            if behind < all {
                heard.last = Last::Word(Spot::Value(flag, self.end));
            }
            return Err((Wrong::MissingValue(flag), typed));
        }
        let end = self.value(flag, start, attached.is_none());
        let kept = matches!(end, Ok(_) | Err((Wrong::Unclosed(_), _)));
        heard.last = Last::Word(if kept {
            Spot::Value(flag, self.offset(start))
        } else {
            Spot::Nothing
        });
        let end = end?;
        (heard.got.flags).push((flag, Some(self.stretch(start, end))));
        Ok(end)
    }

    /// What `read` should answer.
    fn read(&self) -> Answer {
        let heard = self.hear();
        if let Some(mistake) = heard.mistake {
            return Err(mistake);
        }
        // CL-21: "too few arguments are a mistake, and else a missing message
        // or reason is, each of its own kind, at the draft's end".
        let missing = |kind| Err((kind, (self.end, self.end, Held::Text)));
        let got = heard.got;
        if got.args.len() < self.table.number().0 {
            return missing(Wrong::MissingArguments);
        }
        match self.table.then {
            Then::Message(true) if got.rest.is_none() => missing(Wrong::MissingMessage),
            Then::Reason(true, by)
                if got.rest.is_none() && !got.flags.iter().any(|&(flag, _)| Some(flag) == by) =>
            {
                missing(Wrong::MissingReason)
            }
            _ => Ok(got),
        }
    }

    /// What `place_at` should answer, where this draft is cut at the caret.
    fn place(&self) -> (Spot, Vec<usize>) {
        let heard = self.hear();
        let open = self.table.open(&heard.got.flags[..heard.before]);
        match heard.last {
            Last::Flag { mention: true, .. } => (Spot::Nothing, Vec::new()),
            Last::Flag { start, .. } => (Spot::Flag(start), open),
            Last::Word(spot) => (spot, Vec::new()),
            Last::Space if heard.mistake.is_some() => (Spot::Nothing, Vec::new()),
            Last::Space => {
                let most = self.table.number().1;
                let room = most.is_none_or(|most| heard.got.args.len() < most);
                let argument = !heard.ended && room && !matches!(self.table.wants, Wants::Nobody);
                let open = if heard.ended { Vec::new() } else { open };
                (Spot::Between(argument), open)
            }
        }
    }
}

fn wanted(table: &Own, text: &str, from: usize, mentions: &[(usize, usize)]) -> Answer {
    Draft::new(table, text, from, mentions, text.len()).read()
}

/// CL-13: "by the text before the caret alone". Strictly inside a mention
/// and at the end of the command's name nothing completes.
fn wanted_place(
    table: &Own,
    text: &str,
    from: usize,
    mentions: &[(usize, usize)],
    caret: usize,
) -> (Spot, Vec<usize>) {
    let inside = mentions.iter().any(|&(s, e)| s < caret && caret < e);
    let on_the_name = !part(text, 0, from).ends_with(parts_words);
    if caret < from || inside || (caret == from && on_the_name) {
        return (Spot::Nothing, Vec::new());
    }
    let before: Vec<(usize, usize)> = (mentions.iter().copied())
        .filter(|&(_, e)| e <= caret)
        .collect();
    Draft::new(table, text, from, &before, caret).place()
}

// The commands and the drafts.

fn flag(long: &'static str, short: Option<char>, value: Value) -> OwnFlag {
    OwnFlag { long, short, value }
}

/// The flags of D460's examples: 0 `--reason`, 1 `--dry-run`, 2 `--in`,
/// 3 `--yes`.
fn moderation_flags() -> Vec<OwnFlag> {
    vec![
        flag("reason", Some('r'), Value::One),
        flag("dry-run", Some('n'), Value::No),
        flag("in", Some('i'), Value::Many),
        flag("yes", Some('y'), Value::No),
    ]
}

/// `/kick` and `/ban` as D460 and D461 have them.
fn kick() -> Own {
    Own {
        flags: moderation_flags(),
        wants: Wants::People((1, None)),
        then: Then::Reason(false, Some(0)),
    }
}

/// `/me`.
fn me() -> Own {
    Own {
        flags: Vec::new(),
        wants: Wants::Nobody,
        then: Then::Message(true),
    }
}

/// `/msg`: one person and a message.
fn msg() -> Own {
    Own {
        flags: moderation_flags(),
        wants: Wants::People((1, Some(1))),
        then: Then::Message(false),
    }
}

/// A command of each other kind.
fn commands() -> Vec<Own> {
    let own = |flags, wants, then| Own { flags, wants, then };
    vec![
        kick(),
        me(),
        msg(),
        own(
            moderation_flags(),
            Wants::Rooms((0, Some(2))),
            Then::Nothing,
        ),
        own(
            moderation_flags(),
            Wants::Nobody,
            Then::Reason(true, Some(0)),
        ),
        own(moderation_flags(), Wants::Nobody, Then::Message(true)),
        own(Vec::new(), Wants::Nobody, Then::Reason(true, None)),
        own(Vec::new(), Wants::Nobody, Then::Nothing),
        own(
            vec![
                flag("reason", Some('r'), Value::Many),
                flag("reasons", None, Value::One),
                flag("reason", Some('R'), Value::No),
                flag("rename", Some('r'), Value::No),
            ],
            Wants::Rooms((2, None)),
            Then::Reason(false, Some(1)),
        ),
    ]
}

const LONGS: [&str; 14] = [
    "reason",
    "reasons",
    "re",
    "dry-run",
    "in",
    "invite",
    "yes",
    "a",
    "wide\u{3000}name",
    "über",
    // None of these can be typed.
    "",
    "-yes",
    "in=x",
    "dry run",
];

fn a_flag() -> impl Strategy<Value = OwnFlag> {
    let shorts = vec![
        None,
        Some('r'),
        Some('n'),
        Some('i'),
        Some('y'),
        Some('R'),
        // Neither is a letter.
        Some('1'),
        Some('-'),
    ];
    let values = vec![Value::No, Value::One, Value::Many];
    (select(&LONGS[..]), select(shorts), select(values))
        .prop_map(|(long, short, value)| flag(long, short, value))
}

fn a_number() -> impl Strategy<Value = Number> {
    let most = prop_oneof![2 => Just(None), 3 => (0_usize..4).prop_map(Some)];
    (prop_oneof![3 => Just(0_usize), 2 => 1_usize..3], most)
}

fn a_command() -> impl Strategy<Value = Own> {
    let wants = prop_oneof![
        1 => Just(Wants::Nobody),
        3 => a_number().prop_map(Wants::People),
        2 => a_number().prop_map(Wants::Rooms),
    ];
    let then = prop_oneof![
        1 => Just(Then::Nothing),
        1 => any::<bool>().prop_map(Then::Message),
        3 => (any::<bool>(), prop::option::weighted(0.8, 0_usize..5))
            .prop_map(|(needed, flag)| Then::Reason(needed, flag)),
    ];
    let odd = (prop::collection::vec(a_flag(), 0..6), wants, then)
        .prop_map(|(flags, wants, then)| Own { flags, wants, then });
    prop_oneof![1 => select(commands()), 1 => odd]
}

/// A piece of a draft. The flags are drawn from the command's own table.
#[derive(Clone, Debug)]
enum Piece {
    /// `--`, a flag's name cut short to so many characters, and what follows.
    Long(Index, usize, String),
    /// `-`, some flags' letters, and what follows.
    Short(Vec<Index>, String),
    Text(String),
    Mention(&'static str),
}

/// Puts a text in quotation marks, as D460 says.
fn quoted(mark: char, text: &str) -> String {
    let mut quoted = String::from(mark);
    for c in text.chars() {
        if c == mark || c == '\\' {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push(mark);
    quoted
}

/// Text with everything in it that means something to the reader.
fn odd_text() -> impl Strategy<Value = String> {
    let c = prop_oneof![
        6 => select("ab@#!=-5é —\"'\\\t\n".chars().collect::<Vec<_>>()),
        1 => select(&OTHER_SPACES[..]),
        1 => select(&LONGER_DASHES[..]),
    ];
    prop::collection::vec(c, 0..7).prop_map(String::from_iter)
}

/// Something that may stand as a value.
fn a_value() -> impl Strategy<Value = String> {
    let plain = vec![
        "spam",
        "a",
        "don't",
        "#room:example.org",
        "@bob",
        "-5",
        "-x",
        "",
        "a=b",
    ];
    let broken = vec![
        "\"open",
        "'open --yes",
        "\"x\"y",
        "'a b'c d",
        "\"a\\\"",
        "'a\\'",
    ];
    prop_oneof![
        3 => select(plain).prop_map(str::to_owned),
        2 => (select(vec!['"', '\'']), odd_text()).prop_map(|(mark, text)| quoted(mark, &text)),
        1 => select(broken).prop_map(str::to_owned),
        1 => odd_text(),
    ]
}

/// A line as people type it: whole flags with sound values, and arguments.
fn a_tidy_piece() -> impl Strategy<Value = Piece> {
    let behind = vec![
        "",
        "",
        "=spam",
        " spam",
        " 'a b'",
        "='a \\'b'",
        " #room:example.org",
    ];
    let words = vec!["@carol", "@bob", "#room:example.org", "!id:example.org"];
    prop_oneof![
        2 => (any::<Index>(), select(behind.clone()))
            .prop_map(|(flag, behind)| Piece::Long(flag, 99, behind.to_owned())),
        1 => (any::<Index>(), select(behind))
            .prop_map(|(flag, behind)| Piece::Short(vec![flag], behind.to_owned())),
        4 => select(words).prop_map(|word| Piece::Text(word.to_owned())),
        2 => select(vec!["@Carol Smith", "#The Room"]).prop_map(Piece::Mention),
    ]
}

/// A dash of any kind and what may stand behind it.
fn a_dash() -> impl Strategy<Value = String> {
    let mut dashes = LONGER_DASHES.to_vec();
    dashes.push('-');
    // Characters beside the longer dashes that are none.
    dashes.extend(['\u{200f}', '\u{2016}', '\u{2213}']);
    let behind = vec!["", "n", "dry-run", "-", "—", "−x", "5", "_-", "?", "é", " "];
    (select(dashes), select(behind)).prop_map(|(dash, behind)| format!("{dash}{behind}"))
}

fn a_piece() -> impl Strategy<Value = Piece> {
    let words = vec![
        "@carol",
        "@bob:example.org",
        "@*:example.org",
        "#room:example.org",
        "!id:example.org",
        "--",
        "-",
        "spam",
        "links",
        "don't",
        "'tis",
        "\\",
        "=",
        "\"a b\"",
        "'a --dry-run b'",
        "'a'b",
        "--=x",
        "--zzz",
        "--",
        "@carol",
    ];
    let mentions = vec![
        "@Carol",
        "@Carol Smith",
        "@a\u{a0}",
        "@b ",
        "@x --yes",
        "#The Room",
        "\"Q\" said",
        "Q\"",
        "-n",
        "--yes",
        "5",
        "a=b",
        "b\\",
        "\u{3000}",
        "é",
    ];
    let glued = prop_oneof![
        3 => Just(String::new()),
        3 => a_value().prop_map(|value| format!("={value}")),
        1 => a_value(),
    ];
    let long = (
        any::<Index>(),
        prop_oneof![2 => Just(99_usize), 1 => 0_usize..8],
        glued.clone(),
    );
    let short = (prop::collection::vec(any::<Index>(), 1..4), glued);
    prop_oneof![
        5 => long.prop_map(|(flag, cut, behind)| Piece::Long(flag, cut, behind)),
        3 => short.prop_map(|(flags, behind)| Piece::Short(flags, behind)),
        5 => select(words).prop_map(|word| Piece::Text(word.to_owned())),
        2 => a_value().prop_map(Piece::Text),
        2 => a_dash().prop_map(Piece::Text),
        3 => select(mentions).prop_map(Piece::Mention),
    ]
}

/// What stands before a piece: a space, nothing, or white space of any kind.
fn a_space() -> impl Strategy<Value = String> {
    prop_oneof![
        12 => Just(" ".to_owned()),
        2 => Just(String::new()),
        2 => select(vec!["\t", "\n", "\r", "  ", "\r\n"]).prop_map(str::to_owned),
        1 => select(&OTHER_SPACES[..]).prop_map(String::from),
        1 => select(&OTHER_SPACES[..]).prop_map(|c| format!(" {c}")),
    ]
}

/// A command, a draft of it, and the draft's mentions.
#[derive(Clone, Debug)]
struct Typed {
    table: Own,
    text: String,
    from: usize,
    mentions: Vec<(usize, usize)>,
}

fn typed(table: Own, pieces: &[(String, Piece)], end: &str) -> Typed {
    let mut text = String::from("/ban");
    let mut mentions = Vec::new();
    for (at, (space, piece)) in pieces.iter().enumerate() {
        // The first space ends the command's name.
        text.push_str(if at == 0 { " " } else { space });
        match piece {
            Piece::Long(flag, cut, behind) => {
                text.push_str("--");
                if !table.flags.is_empty() {
                    text.extend(flag.get(&table.flags).long.chars().take(*cut));
                }
                text.push_str(behind);
            }
            Piece::Short(flags, behind) => {
                text.push('-');
                if !table.flags.is_empty() {
                    text.extend(flags.iter().filter_map(|flag| flag.get(&table.flags).short));
                }
                text.push_str(behind);
            }
            Piece::Text(piece) => text.push_str(piece),
            Piece::Mention(name) => {
                mentions.push((text.len(), text.len() + name.len()));
                text.push_str(name);
            }
        }
    }
    text.push_str(end);
    Typed {
        from: behind_the_name(&text),
        table,
        text,
        mentions,
    }
}

/// The start of a command's text, by component 32.
fn behind_the_name(text: &str) -> usize {
    match split_draft(text.as_bytes()) {
        Split::Command { rest, .. } => rest,
        _ => panic!("no command: {text:?}"),
    }
}

fn a_draft() -> impl Strategy<Value = Typed> {
    let odd = || prop::collection::vec((a_space(), a_piece()), 0..6);
    let tidy = prop::collection::vec((Just(" ".to_owned()), a_tidy_piece()), 0..5);
    let pieces = prop_oneof![
        1 => odd(),
        1 => (tidy, odd()).prop_map(|(tidy, odd)| [tidy, odd].concat()),
    ];
    let end = select(vec!["", "", " ", "\n"]);
    (a_command(), pieces, end).prop_map(|(table, pieces, end)| typed(table, &pieces, end))
}

/// The core reads the draft as the second reader does.
fn agrees(tally: &Tally, draft: &Typed) {
    let Typed {
        table,
        text,
        from,
        mentions,
    } = draft;
    let answer = table.core_reads(text.as_bytes(), *from, mentions);
    assert_eq!(
        answer,
        wanted(table, text, *from, mentions),
        "{text:?} with {mentions:?} for {table:?} (the core left, the test right)"
    );
    match &answer {
        Ok(got) => {
            tally.count("read");
            if got.flags.iter().any(|(_, value)| value.is_none()) {
                tally.count("flag without a value");
            }
            for held in (got.flags.iter().filter_map(|&(_, value)| value)).chain(got.args.clone()) {
                tally.count(match held.2 {
                    Held::Text => "text",
                    Held::Mention(_) => "mention",
                    Held::Mixed => "mixed",
                });
            }
            tally.count(match (table.then, got.rest) {
                (_, None) => "no rest",
                (Then::Reason(..), Some(_)) => "reason",
                (_, Some(_)) => "message",
            });
        }
        Err((kind, _)) => tally.count(kind.name()),
    }
}

/// The core says at this caret what the second reader says of the draft cut
/// there.
fn agrees_at(tally: &Tally, draft: &Typed, caret: usize) {
    let Typed {
        table,
        text,
        from,
        mentions,
    } = draft;
    let (place, mut open) = table.core_places(text.as_bytes(), *from, mentions, caret);
    // The core also offers a flag whose name and letter both belong to flags
    // before it, so that no draft can give it. CL-13 offers flags "as far as
    // they can be typed". The test looks past it: the shell's `well_formed`
    // refuses a table with such a flag.
    open.retain(|&at| table.can_be_typed(at));
    let wanted = wanted_place(table, text, *from, mentions, caret);
    // The core calls the `-rb` of `-ra -rb` a flag that is being typed. By
    // `Place::Flag` a flag's letters complete "with no value yet", and by
    // CL-13 nothing does behind a mistake, so the second reader says
    // `Nothing`, as the core does for `-ra -r=b`. The test takes either.
    if matches!(place, Spot::Flag(_)) && wanted.0 == Spot::Nothing {
        let cut = Draft::new(table, text, *from, mentions, caret).hear();
        if cut.second_value {
            return;
        }
    }
    tally.count(place.name());
    if !open.is_empty() {
        tally.count("flags offered");
    }
    assert_eq!(
        (place, open),
        wanted,
        "at {caret} of {text:?} with {mentions:?} for {table:?} (the core left, the test right)"
    );
}

// The reader.

/// What the core makes of a draft without mentions, in words: the flags with
/// their values as typed, the arguments, and the message or the reason behind
/// a `|`; or the mistake and what its span holds.
fn said(table: &Own, text: &str) -> String {
    let from = behind_the_name(text);
    let answer = table.core_reads(text.as_bytes(), from, &[]);
    assert_eq!(answer, wanted(table, text, from, &[]), "{text:?}");
    match answer {
        Ok(got) => {
            let mut words: Vec<String> = Vec::new();
            for (flag, value) in got.flags {
                let name = table.flags[flag].long;
                words.push(match value {
                    Some((start, end, _)) => format!("--{name}={}", part(text, start, end)),
                    None => format!("--{name}"),
                });
            }
            words.extend(
                got.args
                    .iter()
                    .map(|&(start, end, _)| part(text, start, end).to_owned()),
            );
            if let Some(rest) = got.rest {
                words.push(format!("| {}", part(text, rest, text.len())));
            }
            words.join(" ")
        }
        Err((kind, (start, end, _))) => format!("{}: {}", kind.name(), part(text, start, end)),
    }
}

/// D460's examples and the readings chosen in verification.md, each with what
/// it says of them.
#[test]
fn the_design_s_examples_are_read_as_it_says() {
    let kick = kick();
    let wide = '\u{3000}';
    let examples = [
        ("/kick @carol spamming links", "@carol | spamming links"),
        ("/kick @carol --reason=text", "--reason=text @carol"),
        ("/kick --reason text @carol", "--reason=text @carol"),
        ("/kick -r text @carol", "--reason=text @carol"),
        ("/kick -rtext @carol", "--reason=text @carol"),
        ("/kick -nr text @carol", "--dry-run --reason=text @carol"),
        ("/kick @carol --dry @bob", "--dry-run @carol @bob"),
        ("/kick @carol don't", "@carol | don't"),
        ("/kick @carol --reason don't", "--reason=don't @carol"),
        (
            "/kick @carol --reason 'a b' -n",
            "--reason='a b' --dry-run @carol",
        ),
        (
            "/kick @carol --reason --dry-run",
            "value with a dash: --dry-run",
        ),
        (
            "/kick @carol --reason=--dry-run",
            "--reason=--dry-run @carol",
        ),
        (
            "/ban @carol spam --dry-run",
            "flag in the reason: --dry-run",
        ),
        ("/ban @carol spam -n", "flag in the reason: -n"),
        ("/ban @carol spam '--dry-run'", "@carol | spam '--dry-run'"),
        ("/ban @carol -- spam --dry-run", "@carol | spam --dry-run"),
        ("/ban @carol —dry-run", "flag in the reason: —dry-run"),
        ("/ban @carol spam —dry-run", "flag in the reason: —dry-run"),
        (
            "/ban @carol --reason —dry-run",
            "value with a dash: —dry-run",
        ),
        ("/ban @carol --reason=—dry-run", "--reason=—dry-run @carol"),
        ("/ban @carol -r a --reason=b", "repeated flag: --reason"),
        ("/ban @carol -nn", "--dry-run --dry-run @carol"),
        ("/ban @carol --zzz", "unknown flag: --zzz"),
        ("/ban @carol -nz", "unknown flag: z"),
        ("/ban @carol -?", "unknown flag: ?"),
        ("/ban @carol -_-", "unknown flag: _"),
        ("/ban @carol oh -_- well", "@carol | oh -_- well"),
        ("/ban @carol -5", "@carol | -5"),
        ("/ban @carol -", "@carol | -"),
        ("/ban @carol --reason -5", "value with a dash: -5"),
        ("/ban @carol spam -- links", "flag in the reason: --"),
        ("/ban @carol -- spam -- links", "@carol | spam -- links"),
        ("/ban @carol 'tis enough", "@carol | 'tis enough"),
        ("/ban @carol 'tis enough --yes", "flag in the reason: --yes"),
        ("/ban @carol -r=text", "--reason==text @carol"),
        ("/ban @carol --reason=", "--reason= @carol"),
        ("/ban @carol --reason= spam", "reason twice: spam"),
        ("/ban @carol -r a spam --yes", "reason twice: spam --yes"),
        ("/ban @carol --yes=1", "unwanted value: --yes"),
        ("/ban @carol --reason", "missing value: --reason"),
        ("/ban @carol -nr", "missing value: r"),
        ("/ban @carol --reason 'a b", "open quotation: 'a b"),
        ("/ban @carol --reason 'a'b c", "text behind a quotation: b"),
        ("/ban @carol --REASON=x", "unknown flag: --REASON"),
        ("/ban \"@carol\"", "missing arguments: "),
        ("/ban --reason=x", "missing arguments: "),
        ("/ban", "missing arguments: "),
    ];
    for (text, answer) in examples {
        assert_eq!(said(&kick, text), answer, "{text:?}");
    }
    // The wide space of a Japanese keyboard.
    let text = format!("/ban @carol spam{wide}--dry-run");
    assert_eq!(said(&kick, &text), "flag in the reason: --dry-run");
    let text = format!("/ban @carol --reason spam{wide}--dry-run");
    assert_eq!(said(&kick, &text), "value with a dash: --dry-run");
    let text = format!("/ban @carol{wide}--dry-run");
    assert_eq!(said(&kick, &text), format!("@carol{wide}--dry-run"));

    let me = me();
    assert_eq!(said(&me, "/me -_- sighs"), "| -_- sighs");
    assert_eq!(said(&me, "/me  -- \"x\n--y"), "| -- \"x\n--y");
    assert_eq!(said(&me, "/me \n "), "missing message: ");

    let msg = msg();
    assert_eq!(
        said(&msg, "/msg @carol -n hi --yes"),
        "--dry-run @carol | hi --yes"
    );
    assert_eq!(
        said(&msg, "/msg @carol @bob hello"),
        "too many arguments: @bob"
    );
    assert_eq!(
        said(&msg, "/msg @carol -- @bob hello"),
        "@carol | @bob hello"
    );

    let one = Own {
        flags: vec![flag("in", None, Value::Many)],
        wants: Wants::Rooms((0, None)),
        then: Then::Nothing,
    };
    assert_eq!(said(&one, "/leave --=text"), "unknown flag: --");
    assert_eq!(
        said(&one, "/leave --in=a --i b #c !d"),
        "--in=a --in=b #c !d"
    );
    assert_eq!(said(&one, "/leave #c now"), "no place: now");
    assert_eq!(said(&one, "/leave -- #c"), "no place: #c");
}

/// CL-1, CL-2, CL-4 and CL-10 on mentions, whose names hold what would else
/// be read.
#[test]
fn a_mention_is_one_word_and_never_a_flag() {
    let kick = kick();
    let name = "Carol --yes \"x";
    let read = |before: &str, behind: &str| {
        let text = format!("/ban {before}@{name}{behind}");
        let start = "/ban ".len() + before.len();
        let mention = (start, start + 1 + name.len());
        let answer = kick.core_reads(text.as_bytes(), 5, &[mention]);
        assert_eq!(answer, wanted(&kick, &text, 5, &[mention]), "{text:?}");
        (answer, mention)
    };
    let whole = |(start, end): (usize, usize)| (start, end, Held::Mention(0));

    let (answer, mention) = read("", " spam");
    let got = answer.expect("a person and a reason");
    assert_eq!(
        (got.args, got.rest),
        (vec![whole(mention)], Some(mention.1 + 1))
    );

    let (answer, mention) = read("", ",");
    let got = answer.expect("a word that names nobody");
    assert_eq!(got.args, [(mention.0, mention.1 + 1, Held::Mixed)]);

    for before in ["@bob --reason=", "@bob --reason ", "@bob -r", "@bob -nr "] {
        let (answer, mention) = read(before, "");
        let got = answer.expect("a value");
        assert_eq!(
            got.flags.last(),
            Some(&(0, Some(whole(mention)))),
            "{before}"
        );
    }
    for before in ["-", "--", "--reason", "-n"] {
        let (answer, _) = read(before, "=x");
        let (kind, _) = answer.expect_err("a mention in a flag");
        assert_eq!(kind, Wrong::Unknown, "{before}");
    }
}

/// What util-linux's `getopt` 2.39.3, which calls glibc's `getopt_long`,
/// answered on 2026-12-23 for the flags of [`moderation_flags`]: the flags in
/// order, each by its long name, and the other words behind `--`. `!` stands
/// for a mistake. The commands are those the two should agree on, without the
/// words D460 refuses.
///
/// `getopt --options r:ni:y --longoptions reason:,dry-run,in:,yes -- <words>`
const GETOPT: [(&str, &str); 31] = [
    ("@carol --reason=text", "--reason=text -- @carol"),
    ("@carol --reason text", "--reason=text -- @carol"),
    ("-r text @carol", "--reason=text -- @carol"),
    ("-rtext @carol", "--reason=text -- @carol"),
    ("-nr text @carol", "--dry-run --reason=text -- @carol"),
    ("-n -r text @carol", "--dry-run --reason=text -- @carol"),
    ("-nrtext @carol", "--dry-run --reason=text -- @carol"),
    ("-r=text @carol", "--reason==text -- @carol"),
    ("--reason= @carol", "--reason= -- @carol"),
    ("--rea=text @carol", "--reason=text -- @carol"),
    ("--r text @carol", "--reason=text -- @carol"),
    ("--d @carol", "--dry-run -- @carol"),
    ("--dry @carol -y", "--dry-run --yes -- @carol"),
    (
        "--i #a --in=#b -i#c @carol",
        "--in=#a --in=#b --in=#c -- @carol",
    ),
    (
        "@carol --yes @bob -n @dave",
        "--yes --dry-run -- @carol @bob @dave",
    ),
    ("@carol -- --reason=text -n", "-- @carol --reason=text -n"),
    ("@carol -n -- @bob", "--dry-run -- @carol @bob"),
    ("-r n -n @carol", "--reason=n --dry-run -- @carol"),
    ("-ryn @carol", "--reason=yn -- @carol"),
    ("-yn @carol", "--yes --dry-run -- @carol"),
    ("--yes --yes @carol", "--yes --yes -- @carol"),
    ("-inr @carol", "--in=nr -- @carol"),
    ("--reason=a=b @carol", "--reason=a=b -- @carol"),
    ("@carol -", "-- @carol -"),
    ("--zzz @carol", "!"),
    ("-z @carol", "!"),
    ("--yes=1 @carol", "!"),
    ("@carol --reason", "!"),
    ("@carol -r", "!"),
    ("--=text @carol", "!"),
    ("-n5 @carol", "!"),
];

#[test]
fn flags_are_read_as_getopt_long_reads_them() {
    let kick = kick();
    for (words, answer) in GETOPT {
        let text = format!("/kick {words}");
        let heard = kick.core_reads(text.as_bytes(), 6, &[]).map(|got| {
            let mut heard = Vec::new();
            for (flag, value) in got.flags {
                let value = value.map(|(start, end, _)| format!("={}", part(&text, start, end)));
                let name = kick.flags[flag].long;
                heard.push(format!("--{name}{}", value.unwrap_or_default()));
            }
            heard.push("--".to_owned());
            heard.extend(
                got.args
                    .iter()
                    .map(|&(start, end, _)| part(&text, start, end).to_owned()),
            );
            heard.extend(
                got.rest
                    .map(|rest| part(&text, rest, text.len()).to_owned()),
            );
            heard.join(" ")
        });
        assert_eq!(heard.as_deref().unwrap_or("!"), answer, "{words:?}");
    }
}

/// Every line of up to three of these words, for a command of each kind.
#[test]
fn every_short_line_is_read_as_the_design_says() {
    const WORDS: [&str; 21] = [
        "--reason",
        "--reason=a",
        "-r",
        "-rb",
        "-nr",
        "-n",
        "--re",
        "--in",
        "--in=#a",
        "--yes=1",
        "--x",
        "--",
        "-",
        "-5",
        "@carol",
        "#a",
        "spam",
        "\"a",
        "b\"",
        "—n",
        "\u{a0}-n",
    ];
    let tally = Tally::default();
    let mut lines: Vec<String> = vec![String::new()];
    let mut from = 0;
    for _ in 0..3 {
        let longest = from..lines.len();
        from = lines.len();
        for line in longest {
            for word in WORDS {
                lines.push(format!("{} {word}", lines[line]));
            }
        }
    }
    for table in commands() {
        for line in &lines {
            let text = format!("/ban{line}");
            let from = behind_the_name(&text);
            let draft = Typed {
                table: table.clone(),
                text,
                from,
                mentions: Vec::new(),
            };
            agrees(&tally, &draft);
            agrees_at(&tally, &draft, draft.text.len());
        }
    }
    tally.saw(&MISTAKES);
}

#[test]
fn random_drafts_are_read_as_the_design_says() {
    let tally = Tally::default();
    random(12_000, a_draft(), |draft| {
        agrees(&tally, &draft);
        Ok(())
    });
    tally.saw(&MISTAKES);
    tally.saw(&[
        "read",
        "flag without a value",
        "text",
        "mention",
        "mixed",
        "message",
        "reason",
        "no rest",
    ]);
}

// The caret.

/// CL-14: "of a command that is read without a mistake, every caret in an
/// argument, a value, the message or the reason, or at its end, is at that
/// argument, value, message or reason, from the same first byte", but for "a
/// caret behind a `-` with nothing after it".
fn completes_what_runs(tally: &Tally, draft: &Typed) {
    let Typed {
        table,
        text,
        from,
        mentions,
    } = draft;
    let Ok(got) = table.core_reads(text.as_bytes(), *from, mentions) else {
        return;
    };
    let mut parts: Vec<(usize, usize, Spot)> = Vec::new();
    for (flag, value) in got.flags {
        parts.extend(value.map(|(start, end, _)| (start, end, Spot::Value(flag, start))));
    }
    parts.extend((got.args.iter()).map(|&(start, end, _)| (start, end, Spot::Argument(start))));
    parts.extend(got.rest.map(|start| (start, text.len(), Spot::Rest(start))));
    for (start, end, spot) in parts {
        for caret in (start..=end).filter(|&caret| text.is_char_boundary(caret)) {
            let inside = mentions.iter().any(|&(s, e)| s < caret && caret < e);
            // Before the first byte of a word nothing of it is typed. A value
            // of no bytes stands behind a `=` and is at its end there.
            let begun = caret > start || start == end;
            let dash = matches!(spot, Spot::Rest(_)) && part(text, start, caret) == "-";
            if inside || !begun || dash {
                continue;
            }
            let (place, _) = table.core_places(text.as_bytes(), *from, mentions, caret);
            assert_eq!(
                place, spot,
                "at {caret} of {text:?} with {mentions:?} for {table:?}"
            );
            tally.count("what runs");
        }
    }
}

#[test]
fn random_drafts_complete_as_the_design_says() {
    let tally = Tally::default();
    random(3_000, a_draft(), |draft| {
        for caret in (0..=draft.text.len()).filter(|&at| draft.text.is_char_boundary(at)) {
            agrees_at(&tally, &draft, caret);
        }
        completes_what_runs(&tally, &draft);
        Ok(())
    });
    tally.saw(&[
        "nothing",
        "a flag",
        "a value",
        "an argument",
        "between, an argument may follow",
        "between, no argument may follow",
        "the rest",
        "flags offered",
        "what runs",
    ]);
}

#[test]
fn the_caret_s_examples() {
    let kick = kick();
    let at_end =
        |text: &str| kick.core_places(text.as_bytes(), behind_the_name(text), &[], text.len());
    let examples = [
        // The command's name is component 108's to complete.
        ("/ban", Spot::Nothing, vec![]),
        ("/ban ", Spot::Between(true), vec![0, 1, 2, 3]),
        ("/ban -", Spot::Flag(5), vec![0, 1, 2, 3]),
        ("/ban --", Spot::Flag(5), vec![0, 1, 2, 3]),
        ("/ban --re", Spot::Flag(5), vec![0, 1, 2, 3]),
        ("/ban --reason", Spot::Flag(5), vec![0, 1, 2, 3]),
        ("/ban --reason ", Spot::Value(0, 14), vec![]),
        ("/ban --reason=", Spot::Value(0, 14), vec![]),
        ("/ban --reason='a b", Spot::Value(0, 14), vec![]),
        ("/ban --reason a ", Spot::Between(true), vec![1, 2, 3]),
        ("/ban --in #a -n ", Spot::Between(true), vec![0, 2, 3]),
        ("/ban @car", Spot::Argument(5), vec![]),
        ("/ban @carol -- ", Spot::Between(false), vec![]),
        ("/ban @carol spam", Spot::Rest(12), vec![]),
        ("/ban @carol spam -n more", Spot::Rest(12), vec![]),
        ("/ban @carol -r a spam", Spot::Rest(17), vec![]),
        ("/ban --zzz ", Spot::Nothing, vec![]),
        ("/ban --zzz @carol", Spot::Nothing, vec![]),
        ("/ban --reason --yes", Spot::Nothing, vec![]),
    ];
    for (text, place, open) in examples {
        assert_eq!(at_end(text), (place, open), "{text:?}");
    }
}

// Values.

/// CL-5 and CL-12: any text can be given as a value, in the four ways of
/// CL-4, and comes back as it was.
#[test]
fn any_text_given_as_a_value_comes_back() {
    let kick = kick();
    let marks = select(vec!['"', '\'']);
    let texts = prop_oneof![odd_text(), any::<String>()];
    random(2_000, (marks, texts), |(mark, value)| {
        for before in ["--reason=", "--reason ", "-r", "-r ", "-nr\n"] {
            let text = format!("/ban {before}{} -y @carol", quoted(mark, &value));
            let got = kick
                .core_reads(text.as_bytes(), 5, &[])
                .expect("a value and a person");
            let given = got.flags.iter().find(|(flag, _)| *flag == 0);
            let typed = given.and_then(|&(_, value)| value).expect("a value");
            let back = unquote(text.as_bytes(), &[], span(typed));
            prop_assert_eq!(
                String::from_utf8(back).ok(),
                Some(value.clone()),
                "{}",
                text
            );
            prop_assert_eq!((got.args.len(), got.rest), (1, None));
        }
        Ok(())
    });
}

/// CL-12: what a stretch of the draft stands for.
fn stands_for(text: &str, mentions: &[(usize, usize)], start: usize, end: usize) -> String {
    let table = me();
    let draft = Draft::new(&table, text, 0, mentions, text.len());
    let place = |offset| draft.signs.iter().position(|sign| sign.at == offset);
    let Some(open) = place(start).filter(|&open| start < end && draft.is_mark(open)) else {
        return part(text, start, end).to_owned();
    };
    let Some(close) = draft
        .closing(open)
        .filter(|&close| draft.offset(close + 1) == end)
    else {
        return part(text, start, end).to_owned();
    };
    let mark = draft.signs[open].c;
    let mut inside = draft.signs[open + 1..close].iter().peekable();
    let mut plain = String::new();
    while let Some(sign) = inside.next() {
        let escaped = inside.next_if(|next| sign.is('\\') && (next.is(mark) || next.is('\\')));
        plain.push(escaped.unwrap_or(sign).c);
    }
    plain
}

#[test]
fn every_stretch_stands_for_what_the_design_says() {
    let tally = Tally::default();
    let texts = prop_oneof![
        prop::collection::vec(select(vec!['"', '\'', '\\', 'a', ' ', 'é']), 0..9)
            .prop_map(String::from_iter),
        a_value(),
    ];
    let cases = (texts, any::<Index>(), any::<Index>(), any::<bool>());
    random(3_000, cases, |(text, one, other, named)| {
        let bounds: Vec<usize> = (0..=text.len())
            .filter(|&at| text.is_char_boundary(at))
            .collect();
        let (a, b) = (*one.get(&bounds), *other.get(&bounds));
        let mentions = if named && a != b {
            vec![(a.min(b), a.max(b))]
        } else {
            Vec::new()
        };
        for &start in &bounds {
            for &end in bounds.iter().filter(|&&end| end >= start) {
                let asked = Span {
                    start,
                    end,
                    holds: Holds::Text,
                };
                let stands = unquote(text.as_bytes(), &mention_list(&mentions), asked);
                let wanted = stands_for(&text, &mentions, start, end);
                prop_assert_eq!(
                    &stands,
                    wanted.as_bytes(),
                    "{}..{} of {:?}",
                    start,
                    end,
                    text
                );
                tally.count(if stands == text.as_bytes()[start..end] {
                    "as it is"
                } else {
                    "without its marks"
                });
            }
        }
        Ok(())
    });
    tally.saw(&["as it is", "without its marks"]);
}

/// CL-8: "where no quotation mark and no `--` alone stand in the way, a
/// `--dry-run` in a command that takes no message is given, or the command is
/// refused".
#[test]
fn no_dry_run_is_ever_lost() {
    let tally = Tally::default();
    let pieces = || {
        prop::collection::vec((a_space(), a_piece()), 0..4)
            .prop_map(|pieces| {
                let typed = typed(kick(), &pieces, "");
                (
                    typed
                        .text
                        .trim_start_matches("/ban")
                        .trim_start()
                        .to_owned(),
                    typed.mentions.is_empty(),
                )
            })
            .prop_filter(
                "a quotation mark, a mention or a `--` alone",
                |(text, plain)| {
                    *plain
                        && !text.contains(['"', '\''])
                        && !text.split(parts_words).any(|w| w == "--")
                },
            )
    };
    random(3_000, (pieces(), pieces()), |((before, _), (behind, _))| {
        let text = format!("/ban @carol {before} --dry-run {behind}");
        match kick().core_reads(text.as_bytes(), 5, &[]) {
            Ok(got) => {
                prop_assert!(got.flags.iter().any(|&(flag, _)| flag == 1), "{:?}", text);
                tally.count("given");
            }
            Err(_) => tally.count("refused"),
        }
        Ok(())
    });
    tally.saw(&["given", "refused"]);
}

// The names behind white space, and near names.

/// CL-15, read character by character.
fn name_behind_space(text: &str) -> Option<(usize, usize)> {
    let space = |c: char| parts_words(c) || OTHER_SPACES.contains(&c);
    let behind = text.trim_start_matches(space);
    let name = behind
        .strip_prefix('/')
        .filter(|name| !name.starts_with('/'))?;
    let start = text.len() - name.len();
    let end = name.find(space).map_or(text.len(), |end| start + end);
    (behind.len() < text.len()).then_some((start, end))
}

#[test]
fn a_name_is_found_behind_white_space_of_every_kind() {
    let found = |text: &str| behind_space(text.as_bytes()).map(|name| (name.start, name.end));
    assert_eq!(found(" /ban @carol"), Some((2, 5)));
    assert_eq!(found("\n\u{3000}/ban\u{3000}@carol"), Some((5, 8)));
    assert_eq!(found(" /"), Some((2, 2)));
    for text in ["/ban", "//ban", " //ban", " ban", "a /ban", "", " "] {
        assert_eq!(found(text), None, "{text:?}");
    }

    // Every character up to U+FFFF, before the slash and behind the name.
    let mut spaces = 0;
    for c in '\0'..='\u{ffff}' {
        let text = format!("{c}/a{c}b");
        assert_eq!(found(&text), name_behind_space(&text), "{text:?}");
        spaces += usize::from(found(&text).is_some());
        let text = format!(" /a{c}b");
        assert_eq!(found(&text), name_behind_space(&text), "{text:?}");
    }
    assert_eq!(spaces, 4 + OTHER_SPACES.len());

    let mut chars = vec![
        ' ', '\n', '/', '/', 'a', '\u{85}', '\u{180e}', '\u{2060}', '\u{200c}',
    ];
    chars.extend(['\u{3000}', '\u{a0}', '\u{feff}']);
    let texts = prop::collection::vec(select(chars), 0..7).prop_map(String::from_iter);
    random(3_000, texts, |text| {
        prop_assert_eq!(found(&text), name_behind_space(&text), "{:?}", text);
        Ok(())
    });
}

/// CL-16: every name one slip away from this one, of these letters: "one byte
/// changed, left out or added, or two unlike neighbours swapped".
fn slips(name: &[u8], letters: &[u8]) -> BTreeSet<Vec<u8>> {
    let mut slips = BTreeSet::new();
    for at in 0..=name.len() {
        for &letter in letters {
            let mut added = name.to_vec();
            added.insert(at, letter);
            slips.insert(added);
        }
        if at == name.len() {
            break;
        }
        for &letter in letters {
            let mut changed = name.to_vec();
            changed[at] = letter;
            slips.insert(changed);
        }
        let mut left_out = name.to_vec();
        left_out.remove(at);
        slips.insert(left_out);
        if at + 1 < name.len() {
            let mut swapped = name.to_vec();
            swapped.swap(at, at + 1);
            slips.insert(swapped);
        }
    }
    // The name itself, a letter changed into the same one, is no slip.
    slips.remove(name);
    slips
}

/// Every text of up to `longest` of these characters.
fn every_text(letters: &[u8], longest: usize) -> Vec<Vec<u8>> {
    let mut texts: Vec<Vec<u8>> = vec![Vec::new()];
    let mut last = 0;
    for _ in 0..longest {
        let round = last..texts.len();
        last = texts.len();
        for at in round {
            for &letter in letters {
                let mut text = texts[at].clone();
                text.push(letter);
                texts.push(text);
            }
        }
    }
    texts
}

#[test]
fn near_names_are_one_slip_apart() {
    let names = every_text(b"abc", 4);
    for name in &names {
        let slips = slips(name, b"abc");
        for other in &names {
            assert_eq!(
                near(name, other),
                slips.contains(other),
                "{name:?} and {other:?}"
            );
        }
    }
    let every_byte: Vec<u8> = (0..=u8::MAX).collect();
    for name in ["ban", "dry-run", "broadcast"] {
        for slip in slips(name.as_bytes(), &every_byte) {
            assert!(near(name.as_bytes(), &slip), "{name} and {slip:?}");
            assert!(near(&slip, name.as_bytes()), "{slip:?} and {name}");
        }
    }
    assert!(near(b"kcik", b"kick") && near(b"kic", b"kick") && near(b"bann", b"ban"));
    assert!(!near(b"kick", b"kick") && !near(b"op", b"deop") && !near("é".as_bytes(), b"e"));
}

// Patterns and people.

/// CL-17 as a regular expression over the whole ID.
fn expression(pattern: &str) -> Regex {
    let mut expression = String::from(r"\A");
    for c in pattern.chars() {
        match c {
            '*' => expression.push_str(r"(?:.|\n)*"),
            _ if c.is_ascii_punctuation() => expression.extend(['\\', c]),
            _ => expression.push(c),
        }
    }
    expression.push_str(r"\z");
    Regex::new(expression)
}

#[test]
fn a_pattern_matches_what_its_regular_expression_does() {
    let tally = Tally::default();
    let texts = |chars: &str, most: usize| {
        prop::collection::vec(select(chars.chars().collect::<Vec<_>>()), 0..most)
            .prop_map(String::from_iter)
    };
    let cases = (
        texts("ab**?.:@é\n[\\", 8),
        prop::collection::vec(texts("ab?.:é\n*", 4), 8),
        texts("ab.:@", 8),
        any::<bool>(),
    );
    random(1_500, cases, |(pattern, runs, other, filled)| {
        // Half of the IDs are the pattern with something for every `*`.
        let id: String = if filled {
            let mut runs = runs.iter();
            let run = |c| {
                if c == '*' {
                    runs.next().cloned().unwrap_or_default()
                } else {
                    String::from(c)
                }
            };
            pattern.chars().map(run).collect()
        } else {
            other
        };
        let regex = expression(&pattern);
        prop_assert!(
            Regex::try_compile(regex.regex_str()).is_none(),
            "{:?}",
            regex
        );
        for id in [id.as_str(), &id.replacen('a', "b", 1), &format!("{id}b")] {
            let matches = matches_pattern(pattern.as_bytes(), id.as_bytes());
            prop_assert_eq!(matches, regex.is_match(id), "{:?} and {:?}", pattern, id);
            tally.count(if matches { "matches" } else { "does not" });
        }
        Ok(())
    });
    tally.saw(&["matches", "does not"]);
    assert!(matches_pattern(
        b"@*:spam.example.org",
        b"@a:spam.example.org"
    ));
    assert!(!matches_pattern(b"@*:spam.example.org", b"@a:example.org"));
}

/// "must not try every way to share the ID out among the `*`s": a body that
/// did would not end while anyone waits.
#[test]
fn long_patterns_end() {
    let pattern = b"*a".repeat(200);
    let id = b"a".repeat(1_000);
    assert!(matches_pattern(&pattern, &id));
    let mut missed = id.clone();
    missed.push(b'b');
    assert!(!matches_pattern(&pattern, &missed));
    assert!(matches_pattern(&b"*".repeat(2_000), &id));
    assert!(!matches_pattern(
        &[b"*".repeat(1_000), b"b".to_vec()].concat(),
        &id
    ));
}

/// CL-18: "exactly where it matches every user ID". These five share nothing
/// but the `@` and the `:`, so a pattern that is not for everybody misses one.
#[test]
fn a_pattern_names_everybody_where_every_user_id_matches_it() {
    const PEOPLE: [&str; 5] = [
        "@a:b",
        "@b:a",
        "@0:1",
        "@longer/name:example.org:8448",
        "@-:[::1]",
    ];
    for person in PEOPLE {
        assert!(<&ruma::UserId>::try_from(person).is_ok(), "{person}");
    }
    let mut everybody = 0;
    for pattern in every_text(b"*@:a.", 6) {
        let every = PEOPLE
            .iter()
            .all(|person| matches_pattern(&pattern, person.as_bytes()));
        let text = String::from_utf8_lossy(&pattern);
        assert_eq!(names_everybody(&pattern), every, "{text}");
        everybody += usize::from(every);
        // The forms verification.md lists.
        let mut short = text.into_owned();
        while short.contains("**") {
            short = short.replace("**", "*");
        }
        let listed = ["*", "*@*", "@*", "*:*", "@*:*", "*@*:*"].contains(&short.as_str());
        assert_eq!(every, listed, "{short}");
    }
    assert!(everybody > 20, "{everybody}");
}

fn target_name(target: Target) -> &'static str {
    match target {
        Target::User => "user",
        Target::Room => "room",
        Target::Pattern => "pattern",
        Target::Bare => "bare",
    }
}

/// CL-22 by ruma's parsers. A `!` alone is a room ID to ruma, but none by the
/// specification's grammar, `!` and an opaque ID. matrix-sdk has ruma take IDs
/// of any length, where the specification allows 255 bytes. `*` alone is a
/// pattern too, for everybody (D466).
fn named(word: &str) -> &'static str {
    if word == "*" || word.starts_with('@') && word.contains('*') {
        "pattern"
    } else if word.len() > 255 {
        "bare"
    } else if <&ruma::UserId>::try_from(word).is_ok() {
        "user"
    } else if <&ruma::RoomAliasId>::try_from(word).is_ok()
        || word != "!" && <&ruma::RoomId>::try_from(word).is_ok()
    {
        "room"
    } else {
        "bare"
    }
}

#[test]
fn a_word_names_what_the_parsers_of_identifiers_say() {
    let long = "l".repeat(242);
    let signs = ["@", "#", "!", "", "$", "+", " @", "@@", "*"];
    let names = [
        "",
        "carol",
        "Carol Smith",
        "é",
        "*",
        "ca*l",
        "a\0b",
        "a/b",
        long.as_str(),
    ];
    let servers = [
        "",
        ":",
        ":example.org",
        ":example.org:8448",
        ":1.2.3.4",
        ":[::1]",
        ":[::1]:80",
        ":[::1",
        ":exa_mple.org",
        ":example.org:",
        ":example.org:99999",
        ":example.org:123456",
        ":a:b",
        ":*.example.org",
        ":*",
        ":é.example.org",
        ":example.org ",
        ":example.orgs",
        ":-",
    ];
    let tally = Tally::default();
    let check = |word: &str| {
        let kind = target_name(target(word));
        assert_eq!(kind, named(word), "{word:?} (the core left, ruma right)");
        // "What is whole is what `UserId::parse`, `RoomAlias::parse` and
        // `RoomId::parse` take".
        let whole = UserId::parse(word).is_ok()
            || RoomAlias::parse(word).is_ok()
            || RoomId::parse(word).is_ok();
        assert!(kind == "pattern" || whole == (kind != "bare"), "{word:?}");
        tally.count(kind);
    };
    for sign in signs {
        for name in names {
            for server in servers {
                check(&format!("{sign}{name}{server}"));
            }
        }
    }
    // No brackets: ruma wants a whole IPv6 address in them, where the
    // specification's grammar, and so component 4, takes `[:a]`.
    let chars: Vec<char> = "@#!:*.a1é ".chars().collect();
    let words = prop::collection::vec(select(chars), 0..9).prop_map(String::from_iter);
    random(5_000, words, |word| {
        check(&word);
        Ok(())
    });
    tally.saw(&["user", "room", "pattern", "bare"]);
}

// Anything at all.

/// CL-11 and CL-20: nothing panics, and exactly a `from` past the draft's end
/// and mentions that are no mention list (SL-6) are `Malformed`.
#[test]
fn anything_at_all_has_an_answer() {
    let tally = Tally::default();
    let byte = prop_oneof![
        4 => select(b"@#!-=\"'\\ \t\n/*:rniy5".to_vec()),
        1 => select(vec![0xe2_u8, 0x80, 0x94, 0x88, 0x92, 0xc2, 0xa0, 0xe3, 0xef, 0xbb, 0xbf]),
        1 => any::<u8>(),
    ];
    let offset = || prop_oneof![12 => 0_usize..14, 1 => any::<usize>()];
    let mentions = prop_oneof![
        1 => prop::collection::vec((offset(), offset()), 0..3),
        // Mostly a mention list.
        2 => prop::collection::btree_set(0_usize..12, 0..5).prop_map(|ends| {
            let ends: Vec<usize> = ends.into_iter().collect();
            ends.as_chunks().0.iter().map(|&[start, end]| (start, end)).collect()
        }),
    ];
    let cases = (
        a_command(),
        prop::collection::vec(byte, 0..14),
        mentions,
        (offset(), offset(), offset(), offset()),
    );
    random(
        12_000,
        cases,
        |(table, text, mentions, (from, caret, start, end))| {
            let ends = mentions.iter().all(|&(s, e)| s < e && e <= text.len());
            let apart = mentions.windows(2).all(|pair| pair[0].1 <= pair[1].0);
            let malformed = from > text.len() || !ends || !apart;
            let answer = table.core_reads(&text, from, &mentions);
            let (place, open) = table.core_places(&text, from, &mentions, caret);
            if malformed {
                prop_assert_eq!(answer, Err((Wrong::Malformed, (0, 0, Held::Text))));
                prop_assert_eq!((place, open), (Spot::Nothing, Vec::new()));
                tally.count("malformed");
            } else {
                let refused = matches!(answer, Err((Wrong::Malformed, _)));
                prop_assert!(!refused, "{:?} from {} with {:?}", text, from, mentions);
                tally.count("well-formed");
            }
            if caret > text.len() {
                prop_assert_eq!(place, Spot::Nothing);
            }
            let asked = Span {
                start,
                end,
                holds: Holds::Mixed,
            };
            let stands = unquote(&text, &mention_list(&mentions), asked);
            if start > end || end > text.len() {
                prop_assert!(stands.is_empty());
            } else if malformed && from <= text.len() {
                // "where the mentions are not the draft's [...] the bytes are given
                // as they are".
                prop_assert_eq!(&stands[..], &text[start..end]);
            }
            let _ = behind_space(&text);
            let (one, other) = text.split_at(from.min(text.len()));
            prop_assert_eq!(near(one, other), near(other, one));
            prop_assert_eq!(
                names_everybody(&text),
                matches_pattern(&text, b"@x:y") && matches_pattern(&text, b"@z:w")
            );
            if let Ok(word) = std::str::from_utf8(&text) {
                let _ = target(word);
            }
            Ok(())
        },
    );
    tally.saw(&["malformed", "well-formed"]);
}
