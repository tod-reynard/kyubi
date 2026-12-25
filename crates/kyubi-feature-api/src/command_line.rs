// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What is typed behind a slash command's name
//! ([D460](../../../docs/architecture.md#decision-records)), between the
//! core's reader and a command.
//!
//! `kyubi_core::command::read` decides what is a flag, a value, an argument
//! and the rest, and what is wrong. This file gives it a command's table,
//! turns its offsets into text and mentions, asks the core's `target` what
//! a typed word names, and writes the sentences for what is refused.

use std::fmt::Write as _;
use std::ops::Range;

use kyubi_core::command::{
    self, Arguments, Flag, Follows, Holds, Mistake, MistakeKind, Reading, Span, Spot, Table, Takes,
    Target,
};
use kyubi_core::composer::Mention;
use kyubi_matrix::account::mentions::{DraftMention, DraftText, MentionTo};

use crate::composer::{CommandSpec, FlagSpec, FlagTakes, ValueKind};

/// Whom or which room an argument or a value names.
#[derive(Clone, PartialEq, Eq)]
pub enum Named {
    /// Whom a mention names, by the account's own keys.
    Mention(MentionTo),
    /// A whole user ID, room address or room ID, as typed.
    Id(String),
    /// The members whose user IDs this pattern matches.
    Pattern(String),
}

impl std::fmt::Debug for Named {
    /// An identifier is never printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Mention(_) => "Mention(..)",
            Self::Id(_) => "Id(..)",
            Self::Pattern(_) => "Pattern(..)",
        })
    }
}

/// A flag's value.
#[derive(Clone, PartialEq, Eq)]
enum Value {
    Text(String),
    Named(Named),
}

/// What a command was given.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Parsed {
    flags: Vec<(String, Option<Value>)>,
    /// The arguments, in the draft's order.
    pub named: Vec<Named>,
    /// The message or the reason, with its mentions; empty where there is
    /// none.
    pub rest: DraftText,
}

impl std::fmt::Debug for Parsed {
    /// What a person wrote is never printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let flags: Vec<&str> = self.flags.iter().map(|(long, _)| long.as_str()).collect();
        f.debug_struct("Parsed")
            .field("flags", &flags)
            .field("named", &self.named.len())
            .field("rest", &self.rest)
            .finish()
    }
}

impl Parsed {
    /// Whether the flag `long` was given.
    #[must_use]
    pub fn has(&self, long: &str) -> bool {
        self.flags.iter().any(|(name, _)| name == long)
    }

    /// The text given with the flag `long`.
    #[must_use]
    pub fn text(&self, long: &str) -> Option<&str> {
        self.flags.iter().find_map(|(name, value)| match value {
            Some(Value::Text(text)) if name == long => Some(text.as_str()),
            _ => None,
        })
    }

    /// Every text given with the flag `long`.
    #[must_use]
    pub fn texts(&self, long: &str) -> Vec<&str> {
        self.flags
            .iter()
            .filter_map(|(name, value)| match value {
                Some(Value::Text(text)) if name == long => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    /// The people or rooms given with the flag `long`.
    #[must_use]
    pub fn named_by(&self, long: &str) -> Vec<Named> {
        self.flags
            .iter()
            .filter_map(|(name, value)| match value {
                Some(Value::Named(named)) if name == long => Some(named.clone()),
                _ => None,
            })
            .collect()
    }
}

/// Why a command was refused, and where.
#[derive(Clone, PartialEq, Eq)]
pub struct Problem {
    /// A sentence without its capital and full stop. It holds no word of the
    /// user's but a flag's name.
    pub text: String,
    /// The bytes of the draft it is about.
    pub at: Range<usize>,
    /// Whether only something is missing at the end, which is no mistake
    /// while the command is being typed.
    pub unfinished: bool,
}

impl std::fmt::Debug for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Problem")
            .field("text", &self.text)
            .field("at", &self.at)
            .finish_non_exhaustive()
    }
}

/// The core's flags for a command's.
fn flags<'a>(spec: &CommandSpec<'a>) -> Vec<Flag<'a>> {
    spec.flags
        .iter()
        .map(|flag| Flag {
            long: flag.long.as_bytes(),
            short: flag.short.and_then(|c| u8::try_from(c).ok()),
            takes: match flag.takes {
                FlagTakes::Nothing => Takes::Nothing,
                FlagTakes::One(..) => Takes::One,
                FlagTakes::Many(..) => Takes::Many,
            },
        })
        .collect()
}

/// A draft's mentions as the core takes them.
#[must_use]
pub fn core_mentions(draft: &DraftText) -> Vec<Mention> {
    draft
        .mentions
        .iter()
        .map(|mention| Mention {
            start: mention.range.start,
            end: mention.range.end,
        })
        .collect()
}

/// What the core reads in `draft` from the byte `from` on, behind the name of
/// the command `spec`: the spans alone, for a command that has more kinds of
/// values than a [`Parsed`] holds, as a bot's has.
///
/// # Errors
///
/// The core's first mistake, which [`problem`] puts in words.
pub fn reading(spec: &CommandSpec<'_>, draft: &DraftText, from: usize) -> Result<Reading, Mistake> {
    let flags = flags(spec);
    let table = Table {
        flags: &flags,
        arguments: spec.arguments,
        follows: spec.follows,
    };
    command::read(&table, draft.text.as_bytes(), from, &core_mentions(draft))
}

/// Reads what `draft` holds from the byte `from` on, behind the name of the
/// command `spec`.
///
/// # Errors
///
/// The first thing that is wrong with it.
pub fn read(spec: &CommandSpec<'_>, draft: &DraftText, from: usize) -> Result<Parsed, Problem> {
    let mentions = core_mentions(draft);
    let reading = reading(spec, draft, from).map_err(|mistake| problem(spec, draft, mistake))?;
    let mut parsed = Parsed::default();
    for given in reading.flags {
        let Some(flag) = spec.flags.get(given.flag) else {
            continue;
        };
        let value = match (flag.takes, given.value) {
            (FlagTakes::One(kind, _) | FlagTakes::Many(kind, _), Some(span)) => {
                Some(value(spec, flag, kind, draft, &mentions, span)?)
            }
            _ => None,
        };
        parsed.flags.push((flag.long.to_owned(), value));
    }
    let kind = match spec.arguments {
        Arguments::Rooms { .. } => ValueKind::Room,
        Arguments::People { .. } | Arguments::None => ValueKind::Person,
    };
    for span in reading.args {
        let named = named(kind, spec.patterns, draft, &mentions, span)?;
        parsed.named.push(named);
    }
    if let Some(start) = reading.rest {
        parsed.rest = behind(draft, start);
    }
    Ok(parsed)
}

/// What stands at the byte `caret` of a command, for the completion menu.
#[must_use]
pub fn spot(spec: &CommandSpec<'_>, draft: &DraftText, from: usize, caret: usize) -> Spot {
    let flags = flags(spec);
    let table = Table {
        flags: &flags,
        arguments: spec.arguments,
        follows: spec.follows,
    };
    let mentions = core_mentions(draft);
    command::place_at(&table, draft.text.as_bytes(), from, &mentions, caret)
}

/// What `draft` holds from the byte `start` on.
fn behind(draft: &DraftText, start: usize) -> DraftText {
    DraftText {
        text: draft.text.get(start..).unwrap_or_default().to_owned(),
        mentions: draft
            .mentions
            .iter()
            .filter(|mention| mention.range.start >= start)
            .map(|mention| DraftMention {
                range: mention.range.start - start..mention.range.end - start,
                to: mention.to.clone(),
            })
            .collect(),
        ..DraftText::default()
    }
}

/// The text of a span, without its quotation marks.
#[must_use]
pub fn unquoted(draft: &DraftText, mentions: &[Mention], span: Span) -> String {
    let bytes = command::unquote(draft.text.as_bytes(), mentions, span);
    // Only bytes of ASCII are left out of UTF-8.
    String::from_utf8(bytes).unwrap_or_default()
}

/// What is wrong with what stands at `span`, in the words of `text`.
#[must_use]
pub fn refused(span: Span, text: impl Into<String>) -> Problem {
    Problem {
        text: text.into(),
        at: span.start..span.end,
        unfinished: false,
    }
}

/// A flag's value.
fn value(
    spec: &CommandSpec<'_>,
    flag: &FlagSpec<'_>,
    kind: ValueKind<'_>,
    draft: &DraftText,
    mentions: &[Mention],
    span: Span,
) -> Result<Value, Problem> {
    match kind {
        ValueKind::Text | ValueKind::Suggested(_) => {
            Ok(Value::Text(unquoted(draft, mentions, span)))
        }
        ValueKind::OneOf(words) => {
            let given = unquoted(draft, mentions, span);
            if words.iter().any(|(word, _)| *word == given) {
                return Ok(Value::Text(given));
            }
            let words: Vec<&str> = words.iter().map(|(word, _)| *word).collect();
            Err(refused(
                span,
                format!("--{} is one of {}", flag.long, words.join(", ")),
            ))
        }
        ValueKind::Person | ValueKind::Room => {
            named(kind, spec.patterns, draft, mentions, span).map(Value::Named)
        }
    }
}

/// Whom or which room a span names: a mention that stands alone, or what the
/// core's `target` calls a whole identifier. Anything else is refused, since
/// a bare name may be two people's.
fn named(
    kind: ValueKind<'_>,
    patterns: bool,
    draft: &DraftText,
    mentions: &[Mention],
    span: Span,
) -> Result<Named, Problem> {
    let person = kind == ValueKind::Person;
    let bare = if person {
        "pick people from the menu, or write a whole user ID such as @carol:example.org"
    } else {
        "pick rooms from the menu, or write a whole address such as #lab:example.org"
    };
    match span.holds {
        Holds::Mixed => Err(refused(
            span,
            "a mention stands alone, with a space on each side",
        )),
        Holds::Mention(at) => match draft.mentions.get(at).map(|mention| &mention.to) {
            Some(MentionTo::Everyone) => Err(refused(
                span,
                "@room is everybody, and a command does not take it",
            )),
            Some(to @ MentionTo::User(_)) if person => Ok(Named::Mention(to.clone())),
            Some(to @ MentionTo::Room(_)) if !person => Ok(Named::Mention(to.clone())),
            _ => Err(refused(span, bare)),
        },
        Holds::Text => {
            let word = unquoted(draft, mentions, span);
            match command::target(&word) {
                Target::User if person => Ok(Named::Id(word)),
                Target::Room if !person => Ok(Named::Id(word)),
                Target::Pattern if person && !patterns => {
                    Err(refused(span, "this command takes no pattern"))
                }
                Target::Pattern if person && command::names_everybody(word.as_bytes()) => {
                    Err(refused(
                        span,
                        "that pattern is everybody; name a server or a part of the ID",
                    ))
                }
                Target::Pattern if person => Ok(Named::Pattern(word)),
                _ => Err(refused(span, bare)),
            }
        }
    }
}

/// `--long`, or the letter of a flag that has only one.
fn dashed(flag: Option<&FlagSpec<'_>>) -> String {
    flag.map_or_else(|| "the flag".to_owned(), |flag| format!("--{}", flag.long))
}

/// Whether `name`, as it was typed, is safe to repeat: a short one of
/// letters, digits and dashes. Anything else may be somebody's.
#[must_use]
pub fn plain_name(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-';
    !name.is_empty() && name.len() <= 32 && name.chars().all(plain)
}

/// The flag as it was typed, where it is safe to repeat: a name of letters,
/// digits and dashes. Anything else may be somebody's.
fn typed_flag(draft: &DraftText, at: &Range<usize>) -> Option<String> {
    let typed = draft.text.get(at.clone())?;
    let name = typed.trim_start_matches('-');
    plain_name(name).then(|| {
        let dashes = if name.len() == 1 { "-" } else { "--" };
        format!("{dashes}{name}")
    })
}

/// The one of `names` that `typed` was probably meant to be.
pub fn meant<'a>(typed: &str, names: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    names
        .into_iter()
        .find(|name| command::near(typed.as_bytes(), name.as_bytes()))
}

/// The core's mistake in words.
#[must_use]
pub fn problem(spec: &CommandSpec<'_>, draft: &DraftText, mistake: Mistake) -> Problem {
    let at = mistake.span.start..mistake.span.end;
    let flag = |place: usize| dashed(spec.flags.get(place));
    let unfinished = matches!(
        mistake.kind,
        MistakeKind::MissingValue { .. }
            | MistakeKind::UnclosedQuote { .. }
            | MistakeKind::MissingArguments
            | MistakeKind::MissingMessage
            | MistakeKind::MissingReason
    );
    let text = match mistake.kind {
        MistakeKind::UnknownFlag => unknown_flag(spec, draft, &at),
        MistakeKind::AmbiguousFlag => {
            let typed = typed_flag(draft, &at).unwrap_or_default();
            let start = typed.trim_start_matches('-');
            let names: Vec<String> = spec
                .flags
                .iter()
                .filter(|flag| flag.long.starts_with(start))
                .map(|flag| format!("--{}", flag.long))
                .collect();
            format!("{typed} may be {}", names.join(" or "))
        }
        MistakeKind::MissingValue { flag: place } => {
            let value = match spec.flags.get(place).map(|flag| flag.takes) {
                Some(FlagTakes::One(_, word) | FlagTakes::Many(_, word)) => word,
                _ => "value",
            };
            format!("{} needs a {value} behind it", flag(place))
        }
        MistakeKind::UnwantedValue { flag: place } => {
            format!("{} takes no value", flag(place))
        }
        MistakeKind::RepeatedFlag { flag: place } => {
            format!("{} is given twice", flag(place))
        }
        MistakeKind::DashValue { flag: place } => format!(
            "what stands behind {} looks like a flag; put quotation marks around it if it is not",
            flag(place)
        ),
        MistakeKind::UnclosedQuote { flag: place } => {
            format!("the quotation mark behind {} is not closed", flag(place))
        }
        MistakeKind::TextBehindQuote { flag: place } => format!(
            "leave a space behind the closing quotation mark of {}",
            flag(place)
        ),
        MistakeKind::FlagInReason => {
            let rest = spec.rest.trim_matches(['<', '>']);
            format!(
                "the {rest} holds something that looks like a flag; put flags first, or -- \
                 before the {rest}"
            )
        }
        MistakeKind::ReasonTwice { flag: place } => {
            format!(
                "the reason is given twice, by {} and at the end",
                flag(place)
            )
        }
        MistakeKind::TooMany => match spec.arguments {
            Arguments::People { most: Some(1), .. } => "it takes one person".to_owned(),
            Arguments::Rooms { most: Some(1), .. } => "it takes one room".to_owned(),
            _ => "it names too many".to_owned(),
        },
        MistakeKind::NoPlace => match spec.arguments {
            Arguments::None if spec.flags.is_empty() => "nothing may stand behind it".to_owned(),
            Arguments::None => "it takes flags alone".to_owned(),
            Arguments::People { .. } => {
                "it takes people alone: a mention from the menu, or a whole user ID".to_owned()
            }
            Arguments::Rooms { .. } => {
                let rooms = "it takes rooms alone: a room from the menu, or a whole address";
                if spec.flags.iter().any(|flag| flag.long == "reason") {
                    format!("{rooms}. A reason goes behind --reason, in \"quotes\"")
                } else {
                    rooms.to_owned()
                }
            }
        },
        MistakeKind::MissingArguments => match spec.arguments {
            Arguments::Rooms { .. } => "name a room: # lists yours".to_owned(),
            _ => "name somebody: @ lists the people here".to_owned(),
        },
        MistakeKind::MissingMessage => format!("write {} behind it", spec.rest),
        MistakeKind::MissingReason => "write a reason behind it".to_owned(),
        MistakeKind::Malformed => "it could not be read".to_owned(),
    };
    Problem {
        text,
        at,
        unfinished,
    }
}

fn unknown_flag(spec: &CommandSpec<'_>, draft: &DraftText, at: &Range<usize>) -> String {
    let typed = typed_flag(draft, at);
    let mut text = typed.as_ref().map_or_else(
        || "it has no such flag".to_owned(),
        |typed| format!("it has no flag {typed}"),
    );
    let name = typed.as_deref().unwrap_or_default().trim_start_matches('-');
    let near = meant(name, spec.flags.iter().map(|flag| flag.long));
    if let Some(near) = near.filter(|_| name.len() > 1) {
        let _ok = write!(text, "; did you mean --{near}?");
    } else if spec.flags.is_empty() {
        text.push_str(", since it takes none");
    } else {
        let names: Vec<String> = spec
            .flags
            .iter()
            .map(|flag| format!("--{}", flag.long))
            .collect();
        let _ok = write!(text, "; it has {}", names.join(", "));
    }
    if spec.follows != Follows::Nothing {
        if !text.ends_with('?') {
            text.push('.');
        }
        text.push_str(" Put -- before text that starts with a dash");
    }
    text
}

/// Which piece of a command a stretch of its usage line shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    /// Its name.
    Name,
    /// The flag at this place of the table.
    Flag(usize),
    /// Its arguments.
    Arguments,
    /// The message or the reason.
    Rest,
}

/// How a command is written, piece by piece, such as `/ban`,
/// `<person>...`, `[--in <room>]...` and `[<reason>]`.
#[must_use]
pub fn usage(spec: &CommandSpec<'_>) -> Vec<(Piece, String)> {
    let optional = |word: String, needed: bool| if needed { word } else { format!("[{word}]") };
    let mut pieces = vec![(Piece::Name, format!("/{}", spec.name))];
    let arguments = match spec.arguments {
        Arguments::None => None,
        Arguments::People { least, most } => Some(("<person>", least, most)),
        Arguments::Rooms { least, most } => Some(("<room>", least, most)),
    };
    if let Some((word, least, most)) = arguments {
        let mut word = optional(word.to_owned(), least > 0);
        if most != Some(1) {
            word.push_str("...");
        }
        pieces.push((Piece::Arguments, word));
    }
    for (place, flag) in spec.flags.iter().enumerate() {
        let name = flag.short.map_or_else(
            || format!("--{}", flag.long),
            |c| format!("-{c}|--{}", flag.long),
        );
        let piece = match flag.takes {
            FlagTakes::Nothing => format!("[{name}]"),
            FlagTakes::One(_, word) => format!("[{name} <{word}>]"),
            FlagTakes::Many(_, word) => format!("[{name} <{word}>]..."),
        };
        pieces.push((Piece::Flag(place), piece));
    }
    match spec.follows {
        Follows::Nothing => {}
        Follows::Message { needed } | Follows::Reason { needed, .. } => {
            pieces.push((Piece::Rest, optional(spec.rest.to_owned(), needed)));
        }
    }
    pieces
}

/// The usage line in one piece.
#[must_use]
pub fn usage_line(spec: &CommandSpec<'_>) -> String {
    let pieces: Vec<String> = usage(spec).into_iter().map(|(_, text)| text).collect();
    pieces.join(" ")
}

/// Whether a command's table is one the core's rules hold for: every flag's
/// name is of ASCII letters, digits and `-`, does not start with one, and no
/// two flags share a name or a letter.
#[must_use]
pub fn well_formed(spec: &CommandSpec<'_>) -> bool {
    let plain = |name: &str| {
        !name.is_empty()
            && !name.starts_with('-')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    let names_ok = plain(spec.name) && spec.aliases.iter().all(|name| plain(name));
    let flags_ok = spec.flags.iter().enumerate().all(|(n, flag)| {
        plain(flag.long)
            && flag.short.is_none_or(|c| c.is_ascii_alphabetic())
            && spec.flags.iter().skip(n + 1).all(|other| {
                other.long != flag.long && (flag.short.is_none() || other.short != flag.short)
            })
    });
    let reason_ok = match spec.follows {
        Follows::Reason {
            flag: Some(place), ..
        } => spec
            .flags
            .get(place)
            .is_some_and(|flag| matches!(flag.takes, FlagTakes::One(ValueKind::Text, _))),
        _ => true,
    };
    let rest_ok = spec.follows == Follows::Nothing || !spec.rest.is_empty();
    names_ok && flags_ok && reason_ok && rest_ok
}
