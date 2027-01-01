// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The commands of a room's bots in the composer (D920,
//! [MSC4391](https://github.com/matrix-org/matrix-spec-proposals/pull/4391);
//! [features-and-mscs.md, Commands of bots](../../../../docs/features-and-mscs.md#commands-of-bots)).
//!
//! They are Kyubi's to show and to fill in where the `bots` module is offered.
//! The account asks for them when a slash is typed
//! (`kyubi_matrix::account::bots`). Which command a name means, and how one is
//! written so that it means it, is the core's (`resolve` and `written`), as is
//! which parameter a word is for (`share` and `parameter_at`) and which kind
//! of value it is (`fit`). This file makes a command's table of what its bot
//! described, gives the core its words, and puts its answers in sentences.
//!
//! Optional parameters are flags, read by the table as any command's are; the
//! required ones follow in the bot's order. What a bot wrote is a stranger's
//! text: it is shown as text alone, and no user ID of a bot, nor any other
//! identifier it wrote, is in a label or a snapshot (D92). On the screen a
//! bot's user ID stands beside its name where the name does not tell it from
//! another bot of the room.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::{App, Context};
use kyubi_core::bot_command::{
    self as core_bots, BrokenWords, Fill, Kind as CoreKind, Misfit, Reach, Resolved, Shape,
    WordFacts, parameter_at, share, truth, value_words, whole_number,
};
use kyubi_core::command::{Follows, Holds, MistakeKind, Place, Span, Takes};
use kyubi_core::composer::Mention;
use kyubi_feature_api::command_line::{self, Piece, Problem, core_mentions, refused, unquoted};
use kyubi_feature_api::composer::{CommandSpec, FlagSpec, FlagTakes, ValueKind};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::bots::{
    self, Argument, BotCommand, Kind, Listing, Named, Parameter, RoomCommands, Schema,
};
use kyubi_matrix::account::mentions::{DraftText, MentionTo};
use kyubi_matrix::account::rows::{RoomKey, UserKey};

use super::Workspace;
use super::command_line::{Offers, Spot};
use super::people::plain_name;
use crate::accounts::{Reader as For, Text};

/// The module whose switch offers the commands.
const MODULE: &str = "bots";

/// What stands for a parameter whose key has nothing to show.
const NAMELESS: &str = "value";

/// What a bot without a display name is called where its user ID may not
/// stand.
const UNNAMED_BOT: &str = "a bot without a name";

/// What a label calls an identifier that a bot wrote.
const AN_ID: &str = "an ID";

/// How many fixed values a sentence lists. The menu has them all.
const LISTED: usize = 8;

/// The commands of a room's bots.
struct Known {
    commands: Arc<RoomCommands>,
    /// How far the homeserver was heard about them.
    listing: Listing,
    /// Those that can be typed, each as it is written.
    entries: Arc<[BotEntry]>,
}

/// What the bots of the rooms offer, as far as it is known.
#[derive(Default)]
pub(super) struct BotsUi {
    /// By the account's index and the room.
    known: HashMap<(usize, RoomKey), Known>,
    /// Who else is known to be a bot.
    pub(super) writers: super::bot_marks::Writers,
}

impl BotsUi {
    /// Forgets what a removed account was told.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.known.retain(|(of, _), _| *of != account);
        self.writers.forget_account(account);
    }
}

/// A bot's command that can be typed.
#[derive(Clone)]
pub(super) struct BotEntry {
    pub(super) command: BotCommand,
    /// How it is written, without the slash: its name, and the bot's behind an
    /// `@` where the name alone means something else.
    pub(super) handle: String,
    /// What its bot is called.
    pub(super) bot: BotName,
}

/// What a bot is called.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct BotName {
    /// Its display name, where it has one to show.
    name: Option<String>,
    /// Its user ID, where the name does not tell it from another bot of the
    /// room, or there is none.
    id: Option<Arc<str>>,
}

impl std::fmt::Debug for BotName {
    /// Without what it is called.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BotName").finish_non_exhaustive()
    }
}

impl BotName {
    fn of(command: &BotCommand) -> Self {
        let name = plain_name(&command.bot_name);
        let name = (!name.is_empty() && command.bot_name != command.bot_id).then_some(name);
        Self {
            id: name.is_none().then(|| Arc::clone(&command.bot_id)),
            name,
        }
    }

    /// What the writer of a message is called, always with `id` on the screen:
    /// nobody has looked for others of the same name.
    pub(super) fn of_writer(name: &str, id: Option<&str>) -> Self {
        let id = id.map_or_else(|| (None, name), |id| (Some(name), id));
        let name = id.0.map(plain_name).filter(|name| !name.is_empty());
        Self {
            name,
            id: Some(Arc::from(id.1)),
        }
    }

    /// Its display name.
    pub(super) fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Its user ID, where the window draws it.
    pub(super) fn drawn_id(&self) -> Option<&str> {
        self.id.as_deref()
    }

    /// "the bot" and what it is called, for a sentence: with its user ID only
    /// on the screen (D92).
    pub(super) fn said(&self, reader: For) -> String {
        let id = self.id.as_deref().filter(|_| reader == For::Eye);
        match (&self.name, id) {
            (Some(name), Some(id)) => format!("the bot {} {id}", spoken(name)),
            (Some(name), None) => format!("the bot {}", spoken(name)),
            (None, Some(id)) => format!("the bot {id}"),
            (None, None) => UNNAMED_BOT.to_owned(),
        }
    }
}

/// Whether a word of a bot's text is an identifier, or holds one.
fn holds_id(word: &str) -> bool {
    let is_id = |text: &str| {
        let named = bots::names(text);
        named.user || named.room_alias || named.room || named.event
    };
    let bare = |text: &str| is_id(text.trim_end_matches(|c: char| !c.is_alphanumeric()));
    let starts = word.char_indices().filter_map(|(at, c)| {
        let rest = word.get(at..)?;
        let link = rest.starts_with("http") || rest.starts_with("matrix:");
        (matches!(c, '@' | '#' | '!') || link).then_some(rest)
    });
    let mut starts = starts;
    starts.any(|rest| is_id(rest) || bare(rest))
}

/// `text`, which a bot wrote, as a label and a snapshot say it: without the
/// identifiers in it (D92).
pub(super) fn spoken(text: &str) -> String {
    let words = text
        .split(' ')
        .map(|word| if holds_id(word) { AN_ID } else { word });
    words.collect::<Vec<_>>().join(" ")
}

/// What a name behind a slash means among the bots' commands.
pub(super) enum BotNamed {
    Found(Box<BotEntry>),
    /// Several bots have it.
    Several,
    /// One has it, but for the case of its letters it is Kyubi's own.
    Own,
    /// None has, as far as is known.
    Nobody,
}

/// A bot's command with its values, to send.
#[derive(Clone)]
pub(super) struct Order {
    pub(super) command: BotCommand,
    /// What its bot is called.
    pub(super) bot: BotName,
    /// Each value with its parameter's key.
    pub(super) arguments: Vec<(Arc<str>, Argument)>,
    /// The draft, which people in the room read, and which goes once it is
    /// sent.
    pub(super) draft: DraftText,
}

impl std::fmt::Debug for Order {
    /// Without what the user and the bot wrote.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Order")
            .field("command", &self.command)
            .field("arguments", &self.arguments.len())
            .finish_non_exhaustive()
    }
}

impl Workspace {
    /// Whether the commands of bots are offered in `room`.
    pub(super) fn bots_on(&self, account: usize, room: RoomKey) -> bool {
        self.features.offered(account, room, MODULE)
    }

    /// Asks account `account`'s actor for the commands of the bots in `room`,
    /// where they are offered. It asks the homeserver when it is time.
    pub(super) fn load_bots(&self, account: usize, room: RoomKey) {
        if !self.bots_on(account, room) {
            return;
        }
        if let Some(model) = self.accounts.get(account).filter(|m| !m.removed) {
            // A stopped account is asked again with the next slash.
            let _stopped = model.handle.command(Command::LoadBotCommands { room });
        }
    }

    /// Takes the commands of the bots in a room.
    pub(super) fn bots_loaded(
        &mut self,
        account: usize,
        room: RoomKey,
        commands: Arc<RoomCommands>,
        listing: Listing,
        cx: &mut Context<'_, Self>,
    ) {
        if self.accounts.get(account).is_none_or(|m| m.removed) {
            return;
        }
        let known = self.bots.known.get(&(account, room));
        if known.is_some_and(|known| known.listing == listing && known.commands == commands) {
            return;
        }
        let known = Known {
            entries: self.written_all(&commands, account, room, cx),
            commands,
            listing,
        };
        self.bots.known.insert((account, room), known);
        self.completion.answered();
        self.data_revision += 1;
        cx.notify();
    }

    /// What is offered of `commands`, each as it is written.
    fn written_all(
        &self,
        commands: &RoomCommands,
        account: usize,
        room: RoomKey,
        cx: &App,
    ) -> Arc<[BotEntry]> {
        let own = self.own_names(account, room, cx);
        let mut called: HashMap<String, HashSet<UserKey>> = HashMap::new();
        for (_, command) in commands.offered() {
            let name = plain_name(&command.bot_name).to_lowercase();
            called.entry(name).or_default().insert(command.bot);
        }
        let entry = |(at, command): (usize, &BotCommand)| {
            let name = plain_name(&command.bot_name).to_lowercase();
            let mut bot = BotName::of(command);
            if called.get(&name).is_some_and(|bots| bots.len() > 1) {
                bot.id = Some(Arc::clone(&command.bot_id));
            }
            let own = own.contains(&command.typed.to_ascii_lowercase());
            Some(BotEntry {
                command: command.clone(),
                handle: commands.written(own, at)?,
                bot,
            })
        };
        commands.offered().filter_map(entry).collect()
    }

    /// The commands of the bots in `room`, where they are offered and
    /// something is known of them.
    fn bots_at(&self, account: usize, room: RoomKey) -> Option<&Known> {
        let on = self.bots_on(account, room);
        self.bots.known.get(&(account, room)).filter(|_| on)
    }

    /// Whether `user` offers a command in `room`, as far as is known.
    pub(super) fn offers_commands(&self, account: usize, room: RoomKey, user: UserKey) -> bool {
        let known = self.bots_at(account, room);
        known.is_some_and(|known| known.commands.bots().any(|bot| bot == user))
    }

    /// How far the homeserver was heard about the commands of the bots in
    /// `room`; `None` where they are not offered.
    pub(super) fn bots_listing(&self, account: usize, room: RoomKey) -> Option<Listing> {
        let known = self.bots_at(account, room);
        self.bots_on(account, room)
            .then(|| known.map_or(Listing::Awaited, |known| known.listing))
    }

    /// Every command of the bots in `room` that can be typed.
    pub(super) fn bot_entries(&self, account: usize, room: RoomKey) -> Arc<[BotEntry]> {
        let known = self.bots_at(account, room);
        known.map_or_else(|| Arc::from([]), |known| Arc::clone(&known.entries))
    }

    /// What `typed`, which is none of Kyubi's own, means among the commands of
    /// the bots in `room`: a name, or one with a bot behind an `@`.
    pub(super) fn bot_named(
        &self,
        typed: &str,
        account: usize,
        room: RoomKey,
        cx: &App,
    ) -> BotNamed {
        let Some(known) = self.bots_at(account, room) else {
            return BotNamed::Nobody;
        };
        let (name, bot) = typed
            .split_once('@')
            .map_or((typed, None), |(name, bot)| (name, Some(bot)));
        let own = self.is_own_name(name, account, room, cx);
        match known.commands.resolve(own, name, bot) {
            Resolved::Bot(at) => {
                let command = known.commands.at(at);
                let mut entries = known.entries.iter();
                let entry = entries.find(|entry| Some(&entry.command) == command);
                entry.map_or(BotNamed::Nobody, |entry| {
                    BotNamed::Found(Box::new(entry.clone()))
                })
            }
            Resolved::Ambiguous => BotNamed::Several,
            Resolved::Own
                if known
                    .entries
                    .iter()
                    .any(|entry| *entry.command.typed == *name) =>
            {
                BotNamed::Own
            }
            Resolved::Own | Resolved::Unknown => BotNamed::Nobody,
        }
    }
}

/// The parameters that stand behind the flags, in the bot's order.
fn required(command: &BotCommand) -> Vec<&Parameter> {
    command.parameters.iter().filter(|p| !p.optional).collect()
}

/// The parameters that are flags.
fn optional(command: &BotCommand) -> Vec<&Parameter> {
    command.parameters.iter().filter(|p| p.optional).collect()
}

/// What the core asks of a parameter's type.
fn shape(parameter: &Parameter) -> Shape {
    let one = |kind: &Kind| matches!(&parameter.schema, Schema::One(of) if of == kind);
    Shape {
        array: matches!(parameter.schema, Schema::Many(_)),
        boolean: one(&Kind::Boolean),
        text: one(&Kind::Text),
        default_true: parameter.default == Some(Argument::Boolean(true)),
    }
}

fn fills(parameters: &[&Parameter]) -> Vec<Fill> {
    let shapes = parameters.iter().map(|parameter| shape(parameter));
    shapes.map(core_bots::fill).collect()
}

/// A parameter's key as it is shown.
pub(super) fn key(parameter: &Parameter) -> &str {
    if parameter.typed.is_empty() {
        NAMELESS
    } else {
        &parameter.typed
    }
}

/// The fixed values among `kinds`, as they are typed, each with what the bot
/// calls it where that says more; and true and false for a boolean.
fn words(kinds: &[Kind]) -> Vec<(String, &str)> {
    let mut words = Vec::new();
    for kind in kinds {
        match kind {
            Kind::Literal { value, label } => {
                if let Some(word) = literal_word(value) {
                    let help = if **label == *word { "" } else { label };
                    words.push((word, help));
                }
            }
            Kind::Boolean => {
                words.push(("true".to_owned(), ""));
                words.push(("false".to_owned(), ""));
            }
            _ => {}
        }
    }
    words
}

/// A fixed value as a word: a text's own, a number's digits, `true` or
/// `false`.
fn literal_word(value: &Argument) -> Option<String> {
    match value {
        Argument::Text(text) => Some(text.to_string()),
        Argument::Integer(number) => Some(number.to_string()),
        Argument::Boolean(value) => Some(value.to_string()),
        _ => None,
    }
}

/// `word` as it is typed: in quotation marks where it is not one word as it
/// stands (CL-5).
pub(super) fn typed_word(word: &str) -> String {
    let plain = !word.is_empty()
        && !word.starts_with(['"', '\'', '-'])
        && !word.contains(char::is_whitespace);
    // A number is a word with its sign.
    if plain || whole_number(word.as_bytes()).is_some() {
        return word.to_owned();
    }
    format!("\"{}\"", word.replace('\\', "\\\\").replace('"', "\\\""))
}

/// What a value is called in the usage line.
fn value_word(kinds: &[Kind]) -> &'static str {
    match kinds {
        [Kind::Integer] => "number",
        [Kind::Boolean] => "true|false",
        [Kind::User] => "person",
        [Kind::Room | Kind::RoomAlias] => "room",
        [Kind::Event] => "link",
        [Kind::ServerName] => "server",
        [Kind::Text] => "text",
        kinds
            if kinds
                .iter()
                .all(|kind| matches!(kind, Kind::Literal { .. })) =>
        {
            "choice"
        }
        _ => NAMELESS,
    }
}

/// Gives `with` the table of `command`: its optional parameters are the
/// flags, and behind them stands whatever the required ones take. What looks
/// like a flag there is refused, since a bot would get it as a value.
pub(super) fn with_table<R>(command: &BotCommand, with: impl FnOnce(&CommandSpec<'_>) -> R) -> R {
    let flags = optional(command);
    let typed: Vec<Vec<(String, &str)>> = flags
        .iter()
        .map(|flag| words(flag.schema.kinds()))
        .collect();
    let typed: Vec<Vec<(&str, &str)>> = typed
        .iter()
        .map(|words| words.iter().map(|(word, help)| (&**word, *help)).collect())
        .collect();
    let flags: Vec<FlagSpec<'_>> = flags
        .iter()
        .zip(&typed)
        .map(|(flag, words)| {
            let kinds = flag.schema.kinds();
            let kind = if !words.is_empty() {
                ValueKind::Suggested(words)
            } else if kinds.contains(&Kind::User) {
                ValueKind::Person
            } else if kinds.contains(&Kind::Room) || kinds.contains(&Kind::RoomAlias) {
                ValueKind::Room
            } else {
                ValueKind::Text
            };
            FlagSpec {
                long: &flag.typed,
                short: None,
                takes: match core_bots::takes(shape(flag)) {
                    Takes::Nothing => FlagTakes::Nothing,
                    Takes::One => FlagTakes::One(kind, value_word(kinds)),
                    Takes::Many => FlagTakes::Many(kind, value_word(kinds)),
                },
                help: flag.description.as_deref().unwrap_or_default(),
            }
        })
        .collect();
    with(&CommandSpec {
        name: &command.typed,
        summary: command.description.as_deref().unwrap_or_default(),
        flags: &flags,
        follows: Follows::Reason {
            needed: command.parameters.iter().any(|p| !p.optional),
            flag: None,
        },
        rest: NAMELESS,
        ..CommandSpec::PLAIN
    })
}

/// A command's name, its flags and its required parameters, as the line over
/// the composer writes them.
fn pieces(command: &BotCommand) -> Vec<(Piece, String)> {
    let mut pieces = with_table(command, |spec| {
        command_line::usage(&CommandSpec {
            follows: Follows::Nothing,
            ..*spec
        })
    });
    let required = required(command);
    pieces.extend(required.into_iter().map(|parameter| {
        let many = if shape(parameter).array { "..." } else { "" };
        (Piece::Rest, format!("<{}>{many}", key(parameter)))
    }));
    pieces
}

/// How a command is written, without its name and its flags: what the menu
/// shows beside its handle.
pub(super) fn required_usage(command: &BotCommand) -> String {
    let pieces = pieces(command).into_iter();
    let required = pieces.filter(|(piece, _)| *piece == Piece::Rest);
    let required: Vec<String> = required.map(|(_, text)| text).collect();
    required.join(" ")
}

/// The words behind a command's flags as far as the caret's, and where the
/// caret stands among them.
struct Caret {
    /// The place of its word.
    word: usize,
    /// How many words there are, with the one it may begin.
    words: usize,
    /// The word itself, where one is begun.
    span: Option<Span>,
}

/// Where the byte `caret` stands among the words of `draft` from `from` on. A
/// quotation that is still open ends at the caret.
fn caret_at(draft: &DraftText, from: usize, caret: usize) -> Option<Caret> {
    let mentions = core_mentions(draft);
    let words = match value_words(draft.text.as_bytes(), &mentions, from) {
        Ok(words) => words,
        Err(
            BrokenWords::Unclosed { before, start } | BrokenWords::Behind { before, start, .. },
        ) if start <= caret => {
            return Some(Caret {
                word: before,
                words: before + 1,
                span: None,
            });
        }
        Err(BrokenWords::Unclosed { start, .. } | BrokenWords::Behind { start, .. }) => {
            let text = draft.text.as_bytes().get(..start)?;
            let before: Vec<Mention> = mentions.into_iter().filter(|m| m.end <= start).collect();
            value_words(text, &before, from).ok()?
        }
        Err(BrokenWords::Malformed) => return None,
    };
    let within = |word: &Span| word.start <= caret && caret <= word.end;
    Some(match words.iter().position(within) {
        Some(word) => Caret {
            word,
            words: words.len(),
            span: words.get(word).copied(),
        },
        None => Caret {
            word: words.iter().filter(|word| word.end < caret).count(),
            words: words.len() + 1,
            span: None,
        },
    })
}

/// The required parameters that a word at `caret` may be for, and that word.
fn reach(
    command: &BotCommand,
    draft: &DraftText,
    from: usize,
    caret: usize,
) -> Option<(Reach, Option<Span>)> {
    let at = caret_at(draft, from, caret)?;
    let fills = fills(&required(command));
    Some((parameter_at(at.word, at.words, &fills)?, at.span))
}

/// The kinds of the required parameters from `first` up to `last`.
fn kinds_of(command: &BotCommand, first: usize, last: usize) -> Vec<Kind> {
    let required = required(command).into_iter();
    let reached = required.skip(first).take((last + 1).saturating_sub(first));
    reached.flat_map(|p| p.schema.kinds().to_vec()).collect()
}

/// The words that the required parameters from `first` up to `last` offer.
pub(super) fn choices_of(command: &BotCommand, first: usize, last: usize) -> Vec<(String, String)> {
    let kinds = kinds_of(command, first, last);
    let mut all: Vec<(String, String)> = Vec::new();
    for (word, help) in words(&kinds) {
        if all.iter().all(|(known, _)| *known != word) {
            all.push((word, help.to_owned()));
        }
    }
    all
}

/// What the menu completes at `caret` in `command`, which `draft` holds with
/// its flags and values from `from` on: as `command_line::spot`, with the
/// values of the required parameters.
pub(super) fn spot(
    command: &BotCommand,
    draft: &DraftText,
    from: usize,
    caret: usize,
    wanted: bool,
) -> Option<Spot> {
    with_table(command, |spec| {
        let start = match command_line::spot(spec, draft, from, caret).place {
            Place::Rest { start } => Some(start),
            Place::Between { .. } if wanted => Some(caret),
            _ => None,
        };
        let value = start.and_then(|start| value_spot(command, draft, start, caret, wanted));
        value.or_else(|| {
            let found = super::command_line::spot(spec, draft, from, caret, wanted);
            found.ok().flatten()
        })
    })
}

/// The same for a value of a required parameter, the first of which starts
/// at `from`.
fn value_spot(
    command: &BotCommand,
    draft: &DraftText,
    from: usize,
    caret: usize,
    wanted: bool,
) -> Option<Spot> {
    let (reach, span) = reach(command, draft, from, caret)?;
    // Whom or what a mention names is settled.
    if span.is_some_and(|span| span.holds != Holds::Text) {
        return None;
    }
    let start = span.map_or(caret, |span| span.start);
    let typed = draft.text.get(start..caret)?;
    let kinds = kinds_of(command, reach.first, reach.last);
    let people = kinds.contains(&Kind::User);
    let rooms = kinds.contains(&Kind::Room) || kinds.contains(&Kind::RoomAlias);
    let at = |offers, query| {
        Some(Spot {
            offers,
            start,
            query,
        })
    };
    if people && typed.starts_with('@') {
        return at(Offers::People, start + 1);
    }
    if rooms && typed.starts_with('#') {
        return at(Offers::Rooms, start + 1);
    }
    if (wanted || !typed.is_empty()) && !words(&kinds).is_empty() {
        let Reach { first, last } = reach;
        return at(Offers::Choices { first, last }, start);
    }
    match (wanted, people, rooms) {
        (true, true, _) => at(Offers::People, start),
        (true, false, true) => at(Offers::Rooms, start),
        _ => None,
    }
}

/// The line over a composer that holds a bot's command.
pub(super) struct BotHint {
    /// How it is written, and whether the caret stands in the piece.
    pub(super) pieces: Vec<(String, bool)>,
    /// What the parameter at the caret is for, if the caret is in one alone.
    pub(super) about: Option<Text>,
    /// What is wrong with it, if anything is that is not being typed.
    pub(super) problem: Option<String>,
}

/// The line for `command`, which `draft` holds from `from` on.
pub(super) fn hint(
    command: &BotCommand,
    draft: &DraftText,
    from: usize,
    caret: usize,
    addressed: &dyn Fn(RoomKey) -> bool,
) -> BotHint {
    let place = with_table(command, |spec| {
        command_line::spot(spec, draft, from, caret).place
    });
    let flag = match place {
        Place::Value { flag, .. } => Some(flag),
        _ => None,
    };
    let reach = match place {
        Place::Rest { start } => reach(command, draft, start, caret).map(|(reach, _)| reach),
        // Behind the flags the first value comes next.
        Place::Between { .. } => reach(command, draft, caret, caret).map(|(reach, _)| reach),
        _ => None,
    };
    let mut value = 0;
    let pieces = pieces(command).into_iter().map(|(piece, text)| {
        let here = match piece {
            Piece::Flag(at) => flag == Some(at),
            Piece::Rest => {
                value += 1;
                reach.is_some_and(|reach| (reach.first..=reach.last).contains(&(value - 1)))
            }
            Piece::Name | Piece::Arguments => false,
        };
        (text, here)
    });
    let pieces = pieces.collect();
    let parameter = match (flag, reach) {
        (Some(flag), _) => optional(command).get(flag).copied(),
        (None, Some(Reach { first, last })) if first == last => {
            required(command).get(first).copied()
        }
        _ => None,
    };
    BotHint {
        pieces,
        about: parameter
            .and_then(|parameter| Some((key(parameter), parameter.description.as_deref()?)))
            .map(|(key, about)| Text {
                drawn: format!("{key}: {about}"),
                label: format!("{key}: {}", spoken(about)),
            }),
        problem: arguments(command, draft, from, addressed)
            .err()
            // A word that is still being typed is not wrong yet.
            .filter(|problem| !problem.unfinished && problem.at.end != caret)
            .map(|problem| problem.text),
    }
}

/// The values that `draft` gives `command` from `from` on, each with its
/// parameter's key. `addressed` says whether a room has an address.
///
/// # Errors
///
/// The first thing that is wrong with them.
pub(super) fn arguments(
    command: &BotCommand,
    draft: &DraftText,
    from: usize,
    addressed: &dyn Fn(RoomKey) -> bool,
) -> Result<Vec<(Arc<str>, Argument)>, Problem> {
    let reader = Reader {
        draft,
        mentions: core_mentions(draft),
        addressed,
    };
    let (flags, required) = (optional(command), required(command));
    let reading = with_table(command, |spec| {
        command_line::reading(spec, draft, from).map_err(|mistake| {
            let span = mistake.span.start..mistake.span.end;
            let mut problem = command_line::problem(spec, draft, mistake);
            match mistake.kind {
                MistakeKind::MissingReason => problem = missing(&required, 0, draft),
                MistakeKind::FlagInReason => {
                    let flag = "this looks like a flag; put flags first, or -- before the values";
                    flag.clone_into(&mut problem.text);
                    problem.at = span;
                }
                _ => {}
            }
            problem
        })
    })?;
    let mut given: Vec<(Arc<str>, Argument)> = Vec::new();
    for one in reading.flags {
        let Some(flag) = flags.get(one.flag) else {
            continue;
        };
        let what = format!("--{}", flag.typed);
        let value = match one.value {
            None => Argument::Boolean(true),
            Some(span) => reader.value(flag.schema.kinds(), &what, span)?,
        };
        if !matches!(flag.schema, Schema::Many(_)) {
            given.push((Arc::clone(&flag.key), value));
            continue;
        }
        match given.iter_mut().find(|(key, _)| *key == flag.key) {
            Some((_, Argument::Many(values))) => {
                *values = values.iter().cloned().chain([value]).collect();
            }
            _ => given.push((Arc::clone(&flag.key), Argument::Many(Arc::from([value])))),
        }
    }
    let words = match reading.rest {
        Some(start) => value_words(draft.text.as_bytes(), &reader.mentions, start)
            .map_err(|broken| broken_words(broken, draft))?,
        None => Vec::new(),
    };
    let shares = share(words.len(), &fills(&required)).map_err(|misfit| match misfit {
        Misfit::Missing { parameter } => missing(&required, parameter, draft),
        Misfit::TooMany { word } => too_many(&required, words.get(word), draft),
    })?;
    for (parameter, share) in required.iter().zip(shares) {
        let of = words.get(share.from..share.to).unwrap_or_default();
        let value = reader.required(parameter, of)?;
        given.push((Arc::clone(&parameter.key), value));
    }
    Ok(given)
}

/// What a field of a form holds for `parameter`: `None` for nothing, and an
/// error in words where it does not fit.
pub(super) fn field_value(parameter: &Parameter, text: &str) -> Option<Result<Argument, String>> {
    let kinds = parameter.schema.kinds();
    if text.trim().is_empty() {
        return None;
    }
    if !matches!(parameter.schema, Schema::Many(_)) {
        let value = fitting(kinds, text.trim(), text);
        return Some(value.ok_or_else(|| taken(kinds, false)));
    }
    let draft = DraftText {
        text: text.to_owned(),
        ..DraftText::default()
    };
    let reader = Reader {
        draft: &draft,
        mentions: Vec::new(),
        addressed: &|_| false,
    };
    let words = match value_words(text.as_bytes(), &[], 0) {
        Ok(words) => words,
        Err(broken) => return Some(Err(broken_words(broken, &draft).text)),
    };
    let values = words
        .iter()
        .map(|word| reader.value(kinds, NAMELESS, *word))
        .collect::<Result<_, _>>();
    let list = |_| {
        let one = taken(kinds, false);
        format!("values with spaces between them, each {one}")
    };
    Some(values.map(Argument::Many).map_err(list))
}

/// The value among `kinds` that the word `word` is, or as a text all of
/// `whole`.
fn fitting(kinds: &[Kind], word: &str, whole: &str) -> Option<Argument> {
    let named = bots::names(word);
    let facts = WordFacts {
        quoted: false,
        mentioned: false,
        mixed: false,
        integer: whole_number(word.as_bytes()).is_some(),
        boolean: truth(word.as_bytes()).is_some(),
        user: named.user,
        room_alias: named.room_alias,
        room: named.room,
        event: named.event,
        server_name: named.server_name,
    };
    let asked: Vec<CoreKind> = kinds.iter().map(|kind| core_kind(kind, word)).collect();
    let kind = kinds.get(core_bots::fit(&asked, facts)?)?;
    let word: Arc<str> = Arc::from(word);
    Some(match kind {
        Kind::Text => Argument::Text(Arc::from(whole)),
        Kind::ServerName => Argument::Text(word),
        Kind::Integer => Argument::Integer(whole_number(word.as_bytes())?),
        Kind::Boolean => Argument::Boolean(truth(word.as_bytes())?),
        Kind::User => Argument::User(Named::Typed(word)),
        Kind::RoomAlias => Argument::RoomAlias(Named::Typed(word)),
        Kind::Room => Argument::Room(Named::Typed(word)),
        Kind::Event => Argument::Event(word),
        Kind::Literal { value, .. } => value.clone(),
    })
}

/// What a field shows for `value`, so that it reads as that value again;
/// `None` for one that names something by an account's key.
pub(super) fn field_text(value: &Argument) -> Option<String> {
    Some(match value {
        Argument::User(Named::Typed(text))
        | Argument::RoomAlias(Named::Typed(text))
        | Argument::Room(Named::Typed(text))
        | Argument::Event(text) => text.to_string(),
        Argument::User(Named::Key(_))
        | Argument::RoomAlias(Named::Key(_))
        | Argument::Room(Named::Key(_)) => return None,
        Argument::Many(values) => {
            let words = values
                .iter()
                .map(|value| Some(typed_word(&field_text(value)?)));
            words.collect::<Option<Vec<_>>>()?.join(" ")
        }
        one => literal_word(one)?,
    })
}

/// The values that a field offers to pick from, each as it is typed and what
/// the bot calls it where that says more.
pub(super) fn field_choices(parameter: &Parameter) -> Vec<(String, String)> {
    let words = words(parameter.schema.kinds()).into_iter();
    words.map(|(word, help)| (word, help.to_owned())).collect()
}

/// Whether a field takes several values.
pub(super) fn takes_several(parameter: &Parameter) -> bool {
    matches!(parameter.schema, Schema::Many(_))
}

/// Reads the values in a draft.
struct Reader<'a> {
    draft: &'a DraftText,
    mentions: Vec<Mention>,
    addressed: &'a dyn Fn(RoomKey) -> bool,
}

impl Reader<'_> {
    /// The value of a required parameter from its words: each a value of a
    /// list, or one; and several for a last free text, which is taken as it
    /// was typed.
    fn required(&self, parameter: &Parameter, words: &[Span]) -> Result<Argument, Problem> {
        let what = format!("<{}>", key(parameter));
        let kinds = parameter.schema.kinds();
        if matches!(parameter.schema, Schema::Many(_)) {
            let values = words.iter().map(|word| self.value(kinds, &what, *word));
            return values.collect::<Result<_, _>>().map(Argument::Many);
        }
        match words {
            [word] => self.value(kinds, &what, *word),
            [first, .., last] => {
                let text = self.draft.text.get(first.start..last.end);
                Ok(Argument::Text(Arc::from(text.unwrap_or_default())))
            }
            [] => Err(missing(&[parameter], 0, self.draft)),
        }
    }

    /// The value a word is among `kinds`, for the parameter `what`.
    fn value(&self, kinds: &[Kind], what: &str, span: Span) -> Result<Argument, Problem> {
        let word = unquoted(self.draft, &self.mentions, span);
        let first = self.draft.text.as_bytes().get(span.start);
        let to = match span.holds {
            Holds::Mention(at) => self.draft.mentions.get(at).map(|mention| &mention.to),
            Holds::Text | Holds::Mixed => None,
        };
        // Whom a link that became a mention names is read from the link.
        let named = match to {
            Some(MentionTo::Link(link)) => bots::names(link),
            None if span.holds == Holds::Text => bots::names(&word),
            _ => bots::Names::default(),
        };
        let (person, room) = match to {
            Some(MentionTo::User(user)) => (Some(*user), None),
            Some(MentionTo::Room(room)) => (None, Some(*room)),
            _ => (None, None),
        };
        let facts = WordFacts {
            quoted: span.holds == Holds::Text && matches!(first, Some(b'"' | b'\'')),
            mentioned: span.holds != Holds::Text,
            mixed: span.holds == Holds::Mixed,
            integer: whole_number(word.as_bytes()).is_some(),
            boolean: truth(word.as_bytes()).is_some(),
            user: person.is_some() || named.user,
            room_alias: room.is_some_and(self.addressed) || named.room_alias,
            room: room.is_some() || named.room,
            event: named.event,
            server_name: named.server_name,
        };
        let asked: Vec<CoreKind> = kinds.iter().map(|kind| core_kind(kind, &word)).collect();
        let text = || match to {
            Some(MentionTo::Link(link)) => Arc::from(link.as_str()),
            _ => Arc::from(word.as_str()),
        };
        let kind = core_bots::fit(&asked, facts).and_then(|at| kinds.get(at));
        let value = kind.and_then(|kind| {
            Some(match kind {
                Kind::Text | Kind::ServerName => Argument::Text(Arc::from(word.as_str())),
                Kind::Integer => Argument::Integer(whole_number(word.as_bytes())?),
                Kind::Boolean => Argument::Boolean(truth(word.as_bytes())?),
                Kind::User => {
                    Argument::User(person.map_or_else(|| Named::Typed(text()), Named::Key))
                }
                Kind::RoomAlias => {
                    Argument::RoomAlias(room.map_or_else(|| Named::Typed(text()), Named::Key))
                }
                Kind::Room => Argument::Room(room.map_or_else(|| Named::Typed(text()), Named::Key)),
                Kind::Event => Argument::Event(text()),
                Kind::Literal { value, .. } => value.clone(),
            })
        });
        value.ok_or_else(|| refused(span, format!("{what} is {}", taken(kinds, true))))
    }
}

/// A kind as the core takes it, for the word `word`.
fn core_kind(kind: &Kind, word: &str) -> CoreKind {
    match kind {
        Kind::Text => CoreKind::Text,
        Kind::Integer => CoreKind::Integer,
        Kind::Boolean => CoreKind::Boolean,
        Kind::User => CoreKind::User,
        Kind::ServerName => CoreKind::ServerName,
        Kind::RoomAlias => CoreKind::RoomAlias,
        Kind::Room => CoreKind::Room,
        Kind::Event => CoreKind::Event,
        Kind::Literal { value, .. } => CoreKind::Literal {
            equal: match value {
                Argument::Text(text) => **text == *word,
                Argument::Integer(number) => whole_number(word.as_bytes()) == Some(*number),
                Argument::Boolean(value) => truth(word.as_bytes()) == Some(*value),
                _ => false,
            },
            text: matches!(value, Argument::Text(_)),
        },
    }
}

/// What a value of `kinds` is, in words. Of many fixed values the first few
/// are named, and none that is an identifier (D92). `menu` says whether a menu
/// offers them where the value is typed.
fn taken(kinds: &[Kind], menu: bool) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut fixed: Vec<String> = Vec::new();
    let mut more = 0_usize;
    for kind in kinds {
        let part = match kind {
            Kind::Literal { value, .. } => {
                match literal_word(value) {
                    Some(word) if fixed.len() < LISTED && !holds_id(&word) => fixed.push(word),
                    _ => more += 1,
                }
                continue;
            }
            Kind::Text => "text",
            Kind::Integer => "a whole number",
            Kind::Boolean => "true or false",
            Kind::User if menu => "a person: a mention from the menu, or a whole user ID",
            Kind::User => "a person's whole user ID, or a link to them",
            Kind::ServerName => "a server's name",
            Kind::RoomAlias if menu => {
                "a room with an address: one from the menu, or its whole address"
            }
            Kind::RoomAlias => "a room's whole address",
            Kind::Room if menu => "a room: one from the menu, or a link to it",
            Kind::Room => "a link to a room",
            Kind::Event => "a link to a message",
        };
        parts.push(part.to_owned());
    }
    match (fixed.as_slice(), more) {
        ([], 0) => {}
        ([], _) if menu => parts.insert(0, "a choice from the menu".to_owned()),
        ([], _) => parts.insert(0, "one of the choices".to_owned()),
        ([one], 0) => parts.insert(0, one.clone()),
        (several, 0) => parts.insert(0, format!("one of {}", several.join(", "))),
        (several, more) => {
            let several = several.join(", ");
            let there = if menu { " in the menu" } else { "" };
            parts.insert(0, format!("one of {several} and {more} more{there}"));
        }
    }
    parts.join(", or ")
}

/// Says that the required parameter at place `at` has no value yet.
fn missing(required: &[&Parameter], at: usize, draft: &DraftText) -> Problem {
    let text = required.get(at).map_or_else(
        || "a value is missing".to_owned(),
        |parameter| {
            let kinds = parameter.schema.kinds();
            format!("<{}> is missing: {}", key(parameter), taken(kinds, true))
        },
    );
    Problem {
        text,
        at: draft.text.len()..draft.text.len(),
        unfinished: true,
    }
}

/// Says that no parameter takes `word`.
fn too_many(required: &[&Parameter], word: Option<&Span>, draft: &DraftText) -> Problem {
    let text = if required.is_empty() {
        "it takes nothing here"
    } else {
        "it takes nothing more; put quotation marks around words that belong together"
    };
    Problem {
        text: text.to_owned(),
        at: word.map_or(draft.text.len()..draft.text.len(), |word| {
            word.start..word.end
        }),
        unfinished: false,
    }
}

/// Says what is wrong with a quotation among the values.
fn broken_words(broken: BrokenWords, draft: &DraftText) -> Problem {
    let end = draft.text.len();
    let (text, at, unfinished) = match broken {
        BrokenWords::Malformed => ("it could not be read", 0..end, false),
        BrokenWords::Unclosed { start, .. } => {
            ("the quotation mark is not closed", start..end, true)
        }
        BrokenWords::Behind { start, at, .. } => (
            "leave a space behind the closing quotation mark",
            start..at,
            false,
        ),
    };
    Problem {
        text: text.to_owned(),
        at,
        unfinished,
    }
}
