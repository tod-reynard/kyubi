// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The commands bots describe in a room (D920,
//! [MSC4391](https://github.com/matrix-org/matrix-spec-proposals/pull/4391);
//! component 160 of [verification.md](../../../../docs/verification.md)).
//!
//! The UI asks for a room's commands with `Command::LoadBotCommands` and is
//! answered with `AccountEvent::BotCommands`: at once with what is known, and
//! once more when a request changed that. Whether a description may be shown,
//! which of its parameters are, which commands are offered and when to ask
//! again are the core's (`kept`, `offered`, `packs_due`); this file asks,
//! reads the events and converts. `Command::SendToBot` sends one.
//!
//! The request is a sliding sync of its own (egress inventory row 1). It
//! names one room, asks for the state events that describe commands and no
//! messages, and carries no extension, so the account's sync loop loses
//! nothing to it. Where the account's store does not know a bot, as it does
//! not know everybody in a room, a second one asks for the bots' member
//! events. Both say "offline", as every request of kyubi's does.
//!
//! A bot that the user ignores offers nothing.
//!
//! What a bot wrote is a stranger's text: it is cut to one line and loses the
//! characters that are not seen, and nothing of it goes into a log.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_core::bot_command::{
    self as decide, Asked, BotCommand as CoreCommand, Described, LARGEST_WHOLE, ParameterFacts,
    Resolved, Written, kept, key_typable, name_typable, offered,
};
use kyubi_core::ids::{self as core_ids, MatrixUri, UriKind};
use kyubi_core::image_packs::packs_due;
use kyubi_core::text_file::{CharShown, char_shown};
use matrix_sdk::config::RequestConfig;
use matrix_sdk::ruma::api::client::sync::sync_events::msc4186;
use matrix_sdk::ruma::events::room::member::MembershipState;
use matrix_sdk::ruma::events::{AnyMessageLikeEventContent, StateEventType};
use matrix_sdk::ruma::presence::PresenceState;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{EventId, OwnedRoomId, OwnedUserId, RoomId};
use matrix_sdk::{Client, Room, RoomState};
use serde_json::{Map, Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;
use tokio::time::Instant;
use tracing::Instrument as _;

use super::actor::{AccountEvent, Busy, SendError};
use super::buttons::Pressed;
use super::image_packs::label;
use super::link_servers::Purpose;
use super::previews::locked;
use super::rows::{Keys, RoomKey, SendFailure, UserKey};
use super::send_as::{SendAs, Target};
use super::threads::ThreadKey;
use crate::fault::{self, Cause};
use crate::log_events;

/// A command's state event, by the name the proposal gives it once it is
/// accepted and by the one it has until then.
const DESCRIPTION: &str = "m.bot.command_description";
const UNSTABLE_DESCRIPTION: &str = "org.matrix.msc4391.command_description";
/// What a message that gives a command says of it.
const INVOCATION: &str = "org.matrix.msc4391.command";
/// The event that gives a command without a message.
pub(super) const HIDDEN_INVOCATION: &str = "org.matrix.msc4391.command_invocation";

/// The request's connection, apart from the sync loop's: at most 16
/// characters, and a word that names no client.
const CONNECTION: &str = "bot-commands";
/// How long a request may take.
const TIMEOUT: Duration = Duration::from_secs(30);

/// The longest name of a command, a parameter or a bot, and the longest fixed
/// value, in characters.
const NAME: usize = 100;
/// The longest description or default, in characters.
const TEXT: usize = 500;
/// The most parameters a command has, and the most choices or defaults of
/// one of them. A description with more is not read.
const PARAMETERS: usize = 32;
const CHOICES: usize = 100;
/// The most commands of one bot, and of a room, that are looked at: of the
/// bots that are in the room and, apart from these, of the others.
const OF_BOT: usize = 100;
const COMMANDS: usize = 500;

/// How far a request that failed is counted back, in milliseconds. The core
/// has a room asked for again ten minutes after the last time (`packs_due`),
/// so after a failure it is asked for again after half a minute. The clock
/// starts that far on, so that there is always so much to go back.
const FAILED_BACK: u64 = 570_000;

/// A command of a bot that a room offers. Its texts are a stranger's.
#[derive(Clone, PartialEq, Eq)]
pub struct BotCommand {
    /// The bot, which described the command itself.
    pub bot: UserKey,
    /// The bot's user ID, for the handle that is typed behind an `@`.
    pub bot_id: Arc<str>,
    /// The bot's display name in the room, or its user ID.
    pub bot_name: Arc<str>,
    /// The command's name as the bot published it, which is what is sent.
    pub name: Arc<str>,
    /// The name as it is typed and shown: with hyphens for white space.
    pub typed: Arc<str>,
    /// What it does.
    pub description: Option<Arc<str>>,
    /// The parameters that Kyubi can fill, in the bot's order.
    pub parameters: Arc<[Parameter]>,
    /// Whether the bot asks for it to be sent without a message.
    pub hidden: bool,
}

impl std::fmt::Debug for BotCommand {
    /// Without the texts and the user ID.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BotCommand")
            .field("bot", &self.bot)
            .field("parameters", &self.parameters.len())
            .field("hidden", &self.hidden)
            .finish_non_exhaustive()
    }
}

/// A parameter of a bot's command.
#[derive(Clone, PartialEq, Eq)]
pub struct Parameter {
    /// Its key, which is what is sent.
    pub key: Arc<str>,
    /// The key as it is shown, and typed as a flag where `optional`: with a
    /// hyphen for each byte that is no letter, digit or hyphen of ASCII, and
    /// none in front. Empty for a required one whose key has nothing to show.
    pub typed: Arc<str>,
    /// What it is for.
    pub description: Option<Arc<str>>,
    /// Whether the command does without it.
    pub optional: bool,
    /// What it takes.
    pub schema: Schema,
    /// What the bot takes where nothing is given: of `schema`'s type.
    pub default: Option<Argument>,
}

impl std::fmt::Debug for Parameter {
    /// Without the texts.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Parameter")
            .field("optional", &self.optional)
            .field("schema", &self.schema)
            .field("default", &self.default)
            .finish_non_exhaustive()
    }
}

/// What a parameter takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Schema {
    /// One value of one kind.
    One(Kind),
    /// One value of any of these kinds.
    AnyOf(Arc<[Kind]>),
    /// A list, each value of any of these kinds.
    Many(Arc<[Kind]>),
}

impl Schema {
    /// The kinds a value may have.
    #[must_use]
    pub fn kinds(&self) -> &[Kind] {
        match self {
            Self::One(kind) => std::slice::from_ref(kind),
            Self::AnyOf(kinds) | Self::Many(kinds) => kinds,
        }
    }
}

/// A kind of value.
#[derive(Clone, PartialEq, Eq)]
pub enum Kind {
    /// Any text.
    Text,
    /// A whole number.
    Integer,
    /// True or false.
    Boolean,
    /// A user ID.
    User,
    /// A server's name.
    ServerName,
    /// A room's address.
    RoomAlias,
    /// A room.
    Room,
    /// An event.
    Event,
    /// One fixed value.
    Literal {
        /// The value: a text, a number or a boolean.
        value: Argument,
        /// What it is shown as.
        label: Arc<str>,
    },
}

impl std::fmt::Debug for Kind {
    /// Without a fixed value.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Text => "Text",
            Self::Integer => "Integer",
            Self::Boolean => "Boolean",
            Self::User => "User",
            Self::ServerName => "ServerName",
            Self::RoomAlias => "RoomAlias",
            Self::Room => "Room",
            Self::Event => "Event",
            Self::Literal { .. } => "Literal(..)",
        })
    }
}

/// A value for a parameter.
#[derive(Clone, PartialEq, Eq)]
pub enum Argument {
    /// A text or a server's name.
    Text(Arc<str>),
    /// A whole number, of at most 2^53 - 1 either way.
    Integer(i64),
    /// True or false.
    Boolean(bool),
    /// A person: mentioned, or their user ID or a link to them.
    User(Named<UserKey>),
    /// A room by its address: mentioned, or the address or a link with it.
    RoomAlias(Named<RoomKey>),
    /// A room: mentioned, or its ID or a link with that.
    Room(Named<RoomKey>),
    /// An event: a link to it that has its room's ID.
    Event(Arc<str>),
    /// The values of a [`Schema::Many`], none of them a list.
    Many(Arc<[Self]>),
}

impl std::fmt::Debug for Argument {
    /// Without the values.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Text(_) => "Text(..)",
            Self::Integer(_) => "Integer(..)",
            Self::Boolean(_) => "Boolean(..)",
            Self::User(_) => "User(..)",
            Self::RoomAlias(_) => "RoomAlias(..)",
            Self::Room(_) => "Room(..)",
            Self::Event(_) => "Event(..)",
            Self::Many(_) => "Many(..)",
        })
    }
}

/// How a value names a person or a room.
#[derive(Clone, PartialEq, Eq)]
pub enum Named<K> {
    /// By the account's key, as a mention does.
    Key(K),
    /// By an identifier or a Matrix link, as typed.
    Typed(Arc<str>),
}

impl<K> std::fmt::Debug for Named<K> {
    /// Without what it names.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Key(_) => "Key(..)",
            Self::Typed(_) => "Typed(..)",
        })
    }
}

/// What a text names, as [`Command::SendToBot`] takes it: the facts the
/// core's `fit` asks of a word.
///
/// [`Command::SendToBot`]: super::actor::Command::SendToBot
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Names {
    /// A user, by ID or link.
    pub user: bool,
    /// A room by its address, or by a link with that.
    pub room_alias: bool,
    /// A room by its ID, or by a link with that.
    pub room: bool,
    /// An event, by a link with its room's ID.
    pub event: bool,
    /// A server.
    pub server_name: bool,
}

/// What `text` names, by the core's parsers.
#[must_use]
pub fn names(text: &str) -> Names {
    Names {
        user: user_id(text).is_some(),
        room_alias: room_alias(text).is_some(),
        room: matches!(place(text), Some(Place { event: None, .. })),
        event: matches!(place(text), Some(Place { event: Some(_), .. })),
        server_name: core_ids::ServerName::parse(text).is_ok(),
    }
}

/// The user ID `text` is or links to.
fn user_id(text: &str) -> Option<String> {
    if core_ids::UserId::parse(text).is_ok() {
        return Some(text.to_owned());
    }
    let uri = MatrixUri::parse_link(text).filter(|uri| uri.kind() == UriKind::User)?;
    String::from_utf8(uri.id().to_vec()).ok()
}

/// The room's address `text` is or links to.
fn room_alias(text: &str) -> Option<String> {
    if core_ids::RoomAlias::parse(text).is_ok() {
        return Some(text.to_owned());
    }
    let uri = MatrixUri::parse_link(text)
        .filter(|uri| uri.kind() == UriKind::RoomAlias && uri.event().is_none())?;
    String::from_utf8(uri.id().to_vec()).ok()
}

/// A room by its ID, or an event in it.
struct Place {
    room: String,
    event: Option<String>,
    via: Vec<String>,
}

/// The room or the event `text` is or links to.
fn place(text: &str) -> Option<Place> {
    if core_ids::RoomId::parse(text).is_ok() {
        return Some(Place {
            room: text.to_owned(),
            event: None,
            via: Vec::new(),
        });
    }
    let uri = MatrixUri::parse_link(text).filter(|uri| uri.kind() == UriKind::RoomId)?;
    let read = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).ok();
    Some(Place {
        room: read(uri.id())?,
        event: match uri.event() {
            Some(event) => Some(read(event)?),
            None => None,
        },
        via: uri.via().iter().filter_map(|server| read(server)).collect(),
    })
}

/// A bot's command to send ([`Command::SendToBot`]).
///
/// [`Command::SendToBot`]: super::actor::Command::SendToBot
pub struct BotCommandSend {
    /// The composer's account, and the user's confirmation.
    pub send_as: SendAs,
    /// The room; its timeline, or its thread's, must be open.
    pub room: RoomKey,
    /// The context of the panel it is sent from.
    pub target: Target,
    /// The thread it goes to.
    pub thread: Option<ThreadKey>,
    /// The bot it is for.
    pub bot: UserKey,
    /// The command's name as published ([`BotCommand::name`]).
    pub name: Arc<str>,
    /// The parameters the values were read for ([`BotCommand::parameters`]).
    pub parameters: Arc<[Parameter]>,
    /// The values, each with its parameter's key ([`Parameter::key`]).
    pub arguments: Vec<(Arc<str>, Argument)>,
    /// What people read in the room; not sent where `hidden`.
    pub body: String,
    /// Whether it goes out without a message ([`BotCommand::hidden`]).
    pub hidden: bool,
    /// Whether the user confirmed writing in a thread of a pooled message.
    pub confirmed: bool,
    /// The button that was pressed, for a command that comes from one: then
    /// `bot` is who wrote its message, which need not describe the command.
    pub button: Option<ButtonPress>,
    /// Answered when queued.
    pub done: oneshot::Sender<Result<(), SendError>>,
}

/// A command that a button sends (D921).
#[derive(Debug)]
pub struct ButtonPress {
    /// The button and its message.
    pub pressed: Pressed,
    /// The thread whose timeline the message stands in; none for the room's,
    /// also for one there that is in a thread.
    pub shown_in: Option<ThreadKey>,
    /// Answered once the press is on its way no more: with the reason if the
    /// homeserver refused it.
    pub over: oneshot::Sender<Option<SendFailure>>,
}

impl std::fmt::Debug for BotCommandSend {
    /// Without what the user wrote and the bot's texts.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BotCommandSend")
            .field("room", &self.room)
            .field("thread", &self.thread)
            .field("bot", &self.bot)
            .field("arguments", &self.arguments.len())
            .field("hidden", &self.hidden)
            .finish_non_exhaustive()
    }
}

/// What a bot's command is sent as.
pub struct Invocation {
    kind: &'static str,
    content: Map<String, Value>,
}

impl std::fmt::Debug for Invocation {
    /// Without the content.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Invocation")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl Invocation {
    /// The event that gives `bot` a command. As a message it mentions the bot
    /// and nobody else, whoever an argument names.
    fn new(
        bot: &OwnedUserId,
        name: &str,
        arguments: Map<String, Value>,
        body: Option<&str>,
    ) -> Self {
        let mut content = Map::new();
        let mut command = Map::new();
        command.insert("command".to_owned(), json!(name));
        command.insert("arguments".to_owned(), Value::Object(arguments));
        content.insert(INVOCATION.to_owned(), Value::Object(command));
        content.insert("m.mentions".to_owned(), json!({ "user_ids": [bot] }));
        let Some(body) = body else {
            return Self {
                kind: HIDDEN_INVOCATION,
                content,
            };
        };
        content.insert("msgtype".to_owned(), json!("m.text"));
        content.insert("body".to_owned(), json!(body));
        Self {
            kind: "m.room.message",
            content,
        }
    }

    /// The event that `send` asks for, or `None` where the account does not
    /// know the bot or what an argument names any more.
    /// `hidden` is whether it goes out without a message.
    pub(crate) async fn of(
        client: &Client,
        keys: &Keys,
        send: &BotCommandSend,
        hidden: bool,
    ) -> Option<Self> {
        let bot = keys.user_id(send.bot)?;
        let mut arguments = Map::new();
        for (key, argument) in &send.arguments {
            let value = match argument {
                Argument::Many(values) => {
                    let mut list = Vec::with_capacity(values.len());
                    for value in values.iter() {
                        list.push(sent(client, keys, value).await?);
                    }
                    Value::Array(list)
                }
                one => sent(client, keys, one).await?,
            };
            arguments.insert(key.as_ref().to_owned(), value);
        }
        let body = (!hidden).then_some(send.body.as_str());
        Some(Self::new(&bot, &send.name, arguments, body))
    }

    /// Puts it in the thread of `root`, whose newest message is `newest`:
    /// the relation the SDK gives a message it sends in a thread itself.
    pub(crate) fn in_thread(mut self, root: &EventId, newest: &EventId) -> Self {
        let relation = json!({
            "rel_type": "m.thread",
            "event_id": root,
            "is_falling_back": true,
            "m.in_reply_to": { "event_id": newest },
        });
        self.content.insert("m.relates_to".to_owned(), relation);
        self
    }

    /// Says which button of the message `event` it comes from, and puts it in
    /// the thread of `root`, if it goes to one.
    pub(crate) fn of_button(
        mut self,
        (key, press): (&str, Value),
        event: &EventId,
        root: Option<&EventId>,
    ) -> Self {
        self.content.insert(key.to_owned(), press);
        match root {
            Some(root) => self.in_thread(root, event),
            None => self,
        }
    }

    /// The content and the type, as the room's send queue takes them.
    pub(crate) fn into_raw(
        self,
    ) -> Result<(Raw<AnyMessageLikeEventContent>, String), matrix_sdk_ui::timeline::Error> {
        let raw = Raw::new(&self.content).map_err(matrix_sdk::Error::from)?;
        Ok((raw.cast_unchecked(), self.kind.to_owned()))
    }
}

/// One value as it is sent. Rooms and events go out as Go's mautrix reads
/// them (`cmdschema.RoomIDValue`, 0.34.0) and as the proposal's example has
/// them; its prose calls the `id` `room_id`.
async fn sent(client: &Client, keys: &Keys, argument: &Argument) -> Option<Value> {
    match argument {
        Argument::Text(text) => Some(json!(text)),
        Argument::Integer(number) => whole(*number).map(|number| json!(number)),
        Argument::Boolean(value) => Some(json!(value)),
        Argument::User(Named::Key(user)) => keys.user_id(*user).map(|user| json!(user)),
        Argument::User(Named::Typed(text)) => user_id(text).map(|user| json!(user)),
        Argument::RoomAlias(Named::Key(room)) => {
            let room = client.get_room(&keys.room_id(*room)?)?;
            room.canonical_alias().map(|alias| json!(alias))
        }
        Argument::RoomAlias(Named::Typed(text)) => room_alias(text).map(|alias| json!(alias)),
        Argument::Room(Named::Key(room)) => {
            let id = keys.room_id(*room)?;
            let via = route(client, keys, &id).await;
            Some(json!({ "type": "room_id", "id": id, "via": via }))
        }
        Argument::Room(Named::Typed(text)) => {
            let named = place(text).filter(|place| place.event.is_none())?;
            let via = named.route(client, keys).await;
            Some(json!({ "type": "room_id", "id": named.room, "via": via }))
        }
        Argument::Event(text) => {
            let named = place(text)?;
            let event = named.event.as_ref()?;
            let via = named.route(client, keys).await;
            Some(json!({ "type": "event_id", "id": named.room, "event_id": event, "via": via }))
        }
        // A list holds no list.
        Argument::Many(_) => None,
    }
}

impl Place {
    /// The servers that know the room: the link's, or else the account's own
    /// answer.
    async fn route(&self, client: &Client, keys: &Keys) -> Vec<String> {
        if !self.via.is_empty() {
            return self.via.clone();
        }
        match <&RoomId>::try_from(self.room.as_str()) {
            Ok(room) => route(client, keys, room).await,
            Err(_) => Vec::new(),
        }
    }
}

/// The servers `room` can be joined through, as a link to it names them
/// (D1320), from the store; none for a room the account is not in.
async fn route(client: &Client, keys: &Keys, room: &RoomId) -> Vec<String> {
    let Some(room) = client.get_room(room) else {
        return Vec::new();
    };
    let named = keys.link_servers().of_room(&room, Purpose::Sent).await;
    let servers = named.unwrap_or_default().servers;
    servers.iter().map(ToString::to_string).collect()
}

/// `number`, where Matrix's JSON holds it.
fn whole(number: i64) -> Option<i64> {
    (-LARGEST_WHOLE..=LARGEST_WHOLE)
        .contains(&number)
        .then_some(number)
}

/// A name as it is typed: its words with hyphens between them.
fn typed(name: &str) -> Option<Arc<str>> {
    label(name, usize::MAX).map(|name| Arc::from(name.replace(' ', "-")))
}

/// Whether `text` has at most `most` characters.
pub(super) fn short(text: &str, most: usize) -> bool {
    text.chars().nth(most).is_none()
}

/// `text`, which a stranger wrote, as it is shown: one line of at most `most`
/// characters, without those that are not drawn as themselves (TF-12).
/// `None` where nothing is left.
pub(super) fn clean(text: &str, most: usize) -> Option<Arc<str>> {
    let mut seen = String::with_capacity(text.len());
    for c in text.chars() {
        let c = if c.is_whitespace() || c.is_control() {
            ' '
        } else {
            c
        };
        if matches!(char_shown(c, seen.chars().next_back()), CharShown::Itself) {
            seen.push(c);
        }
    }
    label(&seen, most)
}

/// Whether every character of `text` is drawn as itself (TF-12).
fn seen(text: &str) -> bool {
    let before = std::iter::once(None).chain(text.chars().map(Some));
    let mut characters = text.chars().zip(before);
    characters.all(|(c, before)| matches!(char_shown(c, before), CharShown::Itself))
}

/// Whether a command's name or a bot's localpart can be typed: the core's
/// answer (BO-13), and no character that a reader does not see.
fn typable(name: &str) -> bool {
    name_typable(name.as_bytes()) && seen(name)
}

/// A description of a command as it was read, before the core has said
/// whether it is one to show.
#[derive(Clone, PartialEq, Eq)]
struct Description {
    bot: OwnedUserId,
    name: Arc<str>,
    typed: Option<Arc<str>>,
    description: Option<Arc<str>>,
    parameters: Vec<Read>,
    hidden: bool,
}

/// A default that is not of its parameter's type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WrongType;

/// A parameter as it was read.
#[derive(Clone, PartialEq, Eq)]
struct Read {
    key: Arc<str>,
    typed: Arc<str>,
    description: Option<Arc<str>>,
    optional: bool,
    /// `None` where Kyubi does not know the type.
    schema: Option<Schema>,
    default: Result<Option<Argument>, WrongType>,
}

impl Description {
    /// The description in the event `json`, with its place in the fixed
    /// order: its state key, and the stable name before the other. `None`
    /// for one that cannot be read at all.
    fn of(json: &str) -> Option<((String, bool), Self)> {
        let event: Value = serde_json::from_str(json).ok()?;
        let unstable = match event.get("type")?.as_str()? {
            DESCRIPTION => false,
            UNSTABLE_DESCRIPTION => true,
            _ => return None,
        };
        let key = event.get("state_key")?.as_str()?.to_owned();
        let bot = OwnedUserId::try_from(event.get("sender")?.as_str()?).ok()?;
        let content = event.get("content")?;
        let name = content.get("command")?.as_str()?;
        if !short(name, NAME) {
            return None;
        }
        let parameters = read_all(content.get("parameters"))?;
        let read = Self {
            name: Arc::from(name),
            typed: typed(name).filter(|typed| typable(typed) && typable(bot.localpart())),
            description: words(content),
            parameters,
            hidden: content.get("hide_invocation").and_then(Value::as_bool) == Some(true),
            bot,
        };
        Some(((key, unstable), read))
    }

    /// The parameters to show, or `None` for a command that is not (BO-8).
    fn kept(&self) -> Option<Arc<[Parameter]>> {
        kept_of(&self.parameters, &self.facts())
    }

    /// What the core is told of the parameters, whose keys are numbered as they
    /// are typed.
    fn facts(&self) -> Vec<ParameterFacts> {
        let mut keys = Numbers::default();
        let facts = self
            .parameters
            .iter()
            .map(|read| read.facts(keys.of(&read.typed), key_typable(read.typed.as_bytes())));
        facts.collect()
    }
}

/// Those of `parameters` that the core keeps, by their `facts` (BO-8).
fn kept_of(parameters: &[Read], facts: &[ParameterFacts]) -> Option<Arc<[Parameter]>> {
    let shown = |at: usize| {
        let read = parameters.get(at)?;
        Some(Parameter {
            key: Arc::clone(&read.key),
            typed: Arc::clone(&read.typed),
            description: read.description.clone(),
            optional: read.optional,
            schema: read.schema.clone()?,
            default: read.default.clone().ok()?,
        })
    };
    kept(facts)?.into_iter().map(shown).collect()
}

/// The parameters that `list` describes; `None` where one of them cannot be
/// read at all.
fn read_all(list: Option<&Value>) -> Option<Vec<Read>> {
    match list {
        None | Some(Value::Null) => Some(Vec::new()),
        Some(list) => {
            let list = list.as_array().filter(|list| list.len() <= PARAMETERS)?;
            list.iter().map(Read::of).collect()
        }
    }
}

/// What the core is told of the parameters in a button's own command, and those
/// that it keeps, if any.
pub(super) type OwnParameters = (Vec<ParameterFacts>, Option<Arc<[Parameter]>>);

/// The parameters in a button's own command; `None` where one cannot be read
/// at all. A form types no key, so they are numbered by their bytes.
pub(super) fn own_parameters(list: Option<&Value>) -> Option<OwnParameters> {
    let read = read_all(list)?;
    let mut keys = Numbers::default();
    let facts = read.iter().map(|read| read.facts(keys.of(&read.key), true));
    let facts: Vec<ParameterFacts> = facts.collect();
    let kept = kept_of(&read, &facts);
    Some((facts, kept))
}

impl Read {
    /// What the core is told of it, whose key has the number `key`.
    fn facts(&self, key: u64, typable: bool) -> ParameterFacts {
        ParameterFacts {
            key,
            optional: self.optional,
            readable: self.schema.is_some(),
            default_fits: self.default.is_ok(),
            typable,
        }
    }

    /// The parameter `value` describes; `None` for one without a key.
    fn of(value: &Value) -> Option<Self> {
        let key = value.get("key")?.as_str().filter(|key| short(key, NAME))?;
        let typed = |byte: u8| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => char::from(byte),
            _ => '-',
        };
        let flag: String = key.bytes().map(typed).collect();
        let flag = flag.trim_start_matches('-');
        let schema = value.get("schema").and_then(schema);
        let default = match (value.get("static_default_value"), &schema) {
            (None | Some(Value::Null), _) => Ok(None),
            (Some(_), None) => Err(WrongType),
            (Some(given), Some(schema)) => default(schema, given).map(Some).ok_or(WrongType),
        };
        Some(Self {
            key: Arc::from(key),
            typed: Arc::from(flag),
            description: words(value),
            optional: value.get("optional").and_then(Value::as_bool) == Some(true),
            schema,
            default,
        })
    }
}

/// The plain text of `of`'s description, as one line.
fn words(of: &Value) -> Option<Arc<str>> {
    let description = of.get("description")?;
    let plain = |part: &&Value| match part.get("mimetype") {
        None => true,
        Some(kind) => kind.as_str() == Some("text/plain"),
    };
    let text = description.as_str().or_else(|| {
        let parts = description.get("m.text")?.as_array()?;
        parts.iter().find(plain)?.get("body")?.as_str()
    })?;
    clean(text, TEXT)
}

/// The type `value` describes, if Kyubi knows it: one that is not described
/// as the proposal has it is not guessed at.
fn schema(value: &Value) -> Option<Schema> {
    let kinds = |list: &Value| -> Option<Arc<[Kind]>> {
        let list = list.as_array()?;
        if list.is_empty() || list.len() > CHOICES {
            return None;
        }
        list.iter().map(kind).collect()
    };
    match value.get("schema_type")?.as_str()? {
        "union" => kinds(value.get("variants")?).map(Schema::AnyOf),
        "array" => {
            let items = value.get("items")?;
            if items.get("schema_type")?.as_str()? == "union" {
                kinds(items.get("variants")?).map(Schema::Many)
            } else {
                kind(items).map(|kind| Schema::Many(Arc::from([kind])))
            }
        }
        _ => kind(value).map(Schema::One),
    }
}

/// The type `value` describes, if it is one that stands in no other's place.
fn kind(value: &Value) -> Option<Kind> {
    match value.get("schema_type")?.as_str()? {
        "primitive" => Some(match value.get("type")?.as_str()? {
            "string" => Kind::Text,
            "integer" => Kind::Integer,
            "boolean" => Kind::Boolean,
            "user_id" => Kind::User,
            "server_name" => Kind::ServerName,
            "room_alias" => Kind::RoomAlias,
            "room_id" => Kind::Room,
            "event_id" => Kind::Event,
            _ => return None,
        }),
        "literal" => {
            let (fixed, text) = match value.get("value")? {
                // It is shown as it is sent, or not at all.
                Value::String(text) if *clean(text, NAME).unwrap_or_default() == **text => {
                    (Argument::Text(Arc::from(text.as_str())), text.clone())
                }
                Value::Bool(value) => (Argument::Boolean(*value), value.to_string()),
                Value::Number(number) => {
                    let number = whole(number.as_i64()?)?;
                    (Argument::Integer(number), number.to_string())
                }
                _ => return None,
            };
            let named = value.get("label").and_then(Value::as_str);
            let label = named
                .and_then(|named| clean(named, NAME))
                .unwrap_or_else(|| Arc::from(text));
            Some(Kind::Literal {
                value: fixed,
                label,
            })
        }
        _ => None,
    }
}

/// The default `value` of a parameter of type `schema`, or `None` where it is
/// not of that type.
fn default(schema: &Schema, value: &Value) -> Option<Argument> {
    let one = |kinds: &[Kind], value: &Value| {
        // A free text is what a value is when it is nothing else.
        let (text, other): (Vec<&Kind>, Vec<&Kind>) =
            kinds.iter().partition(|kind| matches!(kind, Kind::Text));
        let mut kinds = other.into_iter().chain(text);
        kinds.find_map(|kind| of_kind(kind, value))
    };
    match schema {
        Schema::One(_) | Schema::AnyOf(_) => one(schema.kinds(), value),
        Schema::Many(kinds) => {
            let list = value.as_array().filter(|list| list.len() <= CHOICES)?;
            let list = list.iter().map(|value| one(kinds, value));
            list.collect::<Option<_>>().map(Argument::Many)
        }
    }
}

/// `value` as one of `kind`, if it is.
fn of_kind(kind: &Kind, value: &Value) -> Option<Argument> {
    let text = value.as_str().filter(|text| short(text, TEXT));
    match kind {
        // What is shown is what is sent.
        Kind::Text => {
            let text = value.as_str()?;
            Some(Argument::Text(clean(text, TEXT).unwrap_or_default()))
        }
        Kind::Integer => whole(value.as_i64()?).map(Argument::Integer),
        Kind::Boolean => value.as_bool().map(Argument::Boolean),
        Kind::User => {
            let user = text.filter(|text| core_ids::UserId::parse(text).is_ok())?;
            Some(Argument::User(Named::Typed(Arc::from(user))))
        }
        Kind::ServerName => {
            let server = text.filter(|text| core_ids::ServerName::parse(text).is_ok())?;
            Some(Argument::Text(Arc::from(server)))
        }
        Kind::RoomAlias => {
            let alias = text.filter(|text| core_ids::RoomAlias::parse(text).is_ok())?;
            Some(Argument::RoomAlias(Named::Typed(Arc::from(alias))))
        }
        Kind::Room => linked(value, false).map(|link| Argument::Room(Named::Typed(link))),
        Kind::Event => linked(value, true).map(Argument::Event),
        Kind::Literal { value: fixed, .. } => {
            let same = match fixed {
                Argument::Text(fixed) => value.as_str() == Some(fixed),
                Argument::Integer(fixed) => value.as_i64() == Some(*fixed),
                Argument::Boolean(fixed) => value.as_bool() == Some(*fixed),
                _ => false,
            };
            same.then(|| fixed.clone())
        }
    }
}

/// The link to the room, or the event, that `value` names: the two are
/// objects in the proposal, which calls the room `id` in its example and
/// `room_id` in its prose.
fn linked(value: &Value, event: bool) -> Option<Arc<str>> {
    let room = value.get("id").or_else(|| value.get("room_id"))?.as_str()?;
    let room = core_ids::RoomId::parse(room).ok()?;
    let via = value.get("via").and_then(Value::as_array);
    let via: Vec<core_ids::ServerName> = via
        .into_iter()
        .flatten()
        .take(CHOICES)
        .filter_map(|server| core_ids::ServerName::parse(server.as_str()?).ok())
        .collect();
    let uri = match (event, value.get("event_id")) {
        (true, Some(id)) => {
            let id = core_ids::EventId::parse(id.as_str()?).ok()?;
            MatrixUri::of_event(&room, &id, &via)
        }
        (false, None) => MatrixUri::of_room(&room, &via),
        _ => return None,
    };
    Some(Arc::from(uri.format_matrix_to()))
}

/// A number for each text: the same for the same.
#[derive(Clone, Default, PartialEq, Eq)]
struct Numbers(HashMap<Arc<str>, u64>);

impl Numbers {
    fn of(&mut self, text: &Arc<str>) -> u64 {
        let next = u64::try_from(self.0.len()).unwrap_or(u64::MAX);
        *self.0.entry(Arc::clone(text)).or_insert(next)
    }

    /// The number of a text that has one.
    fn known(&self, text: &str) -> Option<u64> {
        self.0.get(text).copied()
    }
}

/// A person who is in the room, as a list of their commands names them.
#[derive(Clone, PartialEq, Eq)]
struct Bot {
    key: UserKey,
    name: Arc<str>,
}

/// The commands described in a room, as the core takes them, and those that
/// are offered. They are numbered once, when the list is made.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct RoomCommands {
    /// Every description, in the fixed order, also of what is not offered:
    /// each place the core gives is one in here.
    described: Vec<Described>,
    /// What is offered, each with its place in `described`, in that order.
    offered: Vec<(usize, BotCommand)>,
    names: Numbers,
    people: Numbers,
    locals: Numbers,
}

impl std::fmt::Debug for RoomCommands {
    /// Without the texts and the user IDs.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomCommands")
            .field("described", &self.described.len())
            .field("offered", &self.offered.len())
            .finish_non_exhaustive()
    }
}

/// One description on its way into [`RoomCommands`].
struct Entry {
    bot_id: Arc<str>,
    /// The name as it is typed; empty where it cannot be.
    typed: Arc<str>,
    joined: bool,
    /// What it is shown as, where it can be.
    command: Option<BotCommand>,
}

impl RoomCommands {
    /// The commands of `descriptions`, which stand in the fixed order; `bots`
    /// are those of the people who described them that are joined to the room
    /// and not ignored (BO-8, BO-9).
    fn of(descriptions: &[Description], bots: &HashMap<OwnedUserId, Bot>) -> Self {
        let mut counts: HashMap<&OwnedUserId, usize> = HashMap::new();
        let (mut here, mut gone) = (0, 0);
        let entries = descriptions.iter().filter_map(|read| {
            let bot = bots.get(&read.bot);
            let of_bot = counts.entry(&read.bot).or_default();
            let of_room = if bot.is_some() { &mut here } else { &mut gone };
            if *of_bot >= OF_BOT || *of_room >= COMMANDS {
                return None;
            }
            *of_bot += 1;
            *of_room += 1;
            let bot_id: Arc<str> = Arc::from(read.bot.as_str());
            let command = bot.and_then(|bot| {
                Some(BotCommand {
                    bot: bot.key,
                    bot_id: Arc::clone(&bot_id),
                    bot_name: Arc::clone(&bot.name),
                    name: Arc::clone(&read.name),
                    typed: read.typed.clone()?,
                    description: read.description.clone(),
                    parameters: read.kept()?,
                    hidden: read.hidden,
                })
            });
            Some(Entry {
                bot_id,
                typed: read.typed.clone().unwrap_or_default(),
                joined: bot.is_some(),
                command,
            })
        });
        Self::numbered(entries)
    }

    /// The list of `entries`, with a number for each bot, localpart and name.
    fn numbered(entries: impl Iterator<Item = Entry>) -> Self {
        let mut list = Self::default();
        let mut commands = Vec::new();
        for entry in entries {
            list.described.push(Described {
                command: CoreCommand {
                    bot: list.people.of(&entry.bot_id),
                    local: list.locals.of(&Arc::from(local_part(&entry.bot_id))),
                    name: list.names.of(&entry.typed),
                },
                joined: entry.joined,
                usable: entry.command.is_some(),
            });
            commands.push(entry.command);
        }
        let places = offered(&list.described).into_iter();
        let shown = places.filter_map(|at| Some((at, commands.get_mut(at)?.take()?)));
        list.offered = shown.collect();
        list
    }

    /// The bots that offer something, one of several commands as often.
    pub fn bots(&self) -> impl Iterator<Item = UserKey> {
        self.offered.iter().map(|(_, command)| command.bot)
    }

    /// What is offered, in the order it is listed, each with its place in the
    /// whole list.
    pub fn offered(&self) -> impl ExactSizeIterator<Item = (usize, &BotCommand)> {
        self.offered.iter().map(|(at, command)| (*at, command))
    }

    /// The command at place `at` of the whole list, if it is offered.
    #[must_use]
    pub fn at(&self, at: usize) -> Option<&BotCommand> {
        let mut offered = self.offered();
        offered.find_map(|(place, command)| (place == at).then_some(command))
    }

    /// Which command `/name` means, or `/name@bot` with a `bot`: a bot's
    /// localpart, or `localpart:server` (BO-10). `own` is whether Kyubi has a
    /// command of that name in small letters, switched off or not.
    #[must_use]
    pub fn resolve(&self, own: bool, name: &str, bot: Option<&str>) -> Resolved {
        let asked = match bot {
            None => Asked::Plain,
            Some(bot) if bot.contains(':') => {
                let known = self.people.known(&format!("@{bot}"));
                known.map_or(Asked::Nobody, Asked::Bot)
            }
            Some(bot) => self.locals.known(bot).map_or(Asked::Nobody, Asked::Local),
        };
        // No list is so long that a name has this number.
        let name = self.names.known(name).unwrap_or(u64::MAX);
        decide::resolve(own, asked, name, &self.described)
    }

    /// How the command at place `at` is written, without its slash: by its
    /// name where that means it, or else with the bot's localpart or that and
    /// its server behind an `@` (BO-10). `own` is as in [`Self::resolve`].
    #[must_use]
    pub fn written(&self, own: bool, at: usize) -> Option<String> {
        let form = decide::written(own, at, &self.described)?;
        let command = self.at(at)?;
        let (name, bot) = (&command.typed, &command.bot_id);
        Some(match form {
            Written::Name => name.to_string(),
            Written::Local => format!("{name}@{}", local_part(bot)),
            Written::Whole => format!("{name}@{}", bot.strip_prefix('@').unwrap_or(bot)),
        })
    }
}

impl From<Vec<BotCommand>> for RoomCommands {
    /// The list of `commands`, whose bots are all in the room.
    fn from(commands: Vec<BotCommand>) -> Self {
        Self::numbered(commands.into_iter().map(|command| Entry {
            bot_id: Arc::clone(&command.bot_id),
            typed: Arc::clone(&command.typed),
            joined: true,
            command: Some(command),
        }))
    }
}

/// A user ID without its `@` and its server.
fn local_part(bot_id: &str) -> &str {
    let id = bot_id.strip_prefix('@').unwrap_or(bot_id);
    id.split_once(':').map_or(id, |(local, _)| local)
}

/// How far the homeserver was heard about a room's commands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Listing {
    /// Not yet: a command that is missing may exist.
    #[default]
    Awaited,
    /// It gave the whole list when it was last asked.
    Whole,
    /// It did not give the list, or not who of the bots is in the room. It is
    /// asked again no sooner than half a minute later.
    Failed,
}

/// What was heard of one room's commands.
#[derive(Clone, Default)]
struct Heard {
    /// When they were last asked for, by [`Reader::now`]; for a request that
    /// failed, [`FAILED_BACK`] before.
    asked: Option<u64>,
    /// What came of it.
    listing: Listing,
    /// The descriptions, in the fixed order.
    descriptions: Arc<[Description]>,
    /// Whether the bots the account's store did not know are joined, and
    /// their display names.
    members: BTreeMap<OwnedUserId, Option<Arc<str>>>,
}

/// The commands of the bots in the account's rooms. What it started ends when
/// this is stopped or dropped.
pub struct Bots {
    reader: Reader,
    tasks: JoinSet<()>,
}

/// What reads and asks.
#[derive(Clone)]
struct Reader {
    client: Client,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    busy: Busy,
    started: Instant,
    heard: Arc<Mutex<HashMap<OwnedRoomId, Heard>>>,
    /// Held while the homeserver is asked, so that a room that is asked for
    /// twice waits for the one answer.
    asking: Arc<tokio::sync::Mutex<()>>,
    /// Held from reading the commands until they are sent, so that the last
    /// answer is the newest.
    answering: Arc<tokio::sync::Mutex<()>>,
}

impl Bots {
    /// The bots of the account whose client is `client`.
    #[must_use]
    pub fn new(
        client: Client,
        keys: Keys,
        events: mpsc::UnboundedSender<AccountEvent>,
        busy: Busy,
    ) -> Self {
        Self {
            reader: Reader {
                client,
                keys,
                events,
                busy,
                started: Instant::now(),
                heard: Arc::default(),
                asking: Arc::default(),
                answering: Arc::default(),
            },
            tasks: JoinSet::new(),
        }
    }

    /// Answers with the commands known in `room`, and asks for them if the
    /// core says it is time and the account is `online`: ten minutes after
    /// the last time, or half a minute after one that failed.
    pub fn load(&mut self, room: RoomKey, online: bool) {
        while self.tasks.try_join_next().is_some() {}
        let reader = self.reader.clone();
        self.tasks.spawn(
            async move {
                let _busy = reader.busy.raise();
                reader.load(room, online).await;
            }
            .instrument(tracing::Span::current()),
        );
    }

    /// Whether the bot of `send` still offers the command it was written for,
    /// as far as is known now: it is in the room and not ignored, and has a
    /// command of that name with the same parameters, which goes out with a
    /// message or without one as before. Nothing is asked of the homeserver.
    pub(crate) async fn offers(&self, send: &BotCommandSend) -> bool {
        let Some(room) = self.reader.room(send.room) else {
            return false;
        };
        let commands = self.reader.commands(&room).await;
        commands.offered().any(|(_, command)| {
            command.bot == send.bot
                && command.name == send.name
                && command.parameters == send.parameters
                && command.hidden == send.hidden
        })
    }

    /// Ends every load, and returns once none holds the client any more.
    pub async fn stop(&mut self) {
        self.tasks.shutdown().await;
    }
}

impl Reader {
    async fn load(&self, key: RoomKey, online: bool) {
        let Some(room) = self.room(key) else {
            return;
        };
        let before = self.answer(key, &room, None).await;
        if !online {
            return;
        }
        {
            let _turn = self.asking.lock().await;
            self.ask(&room).await;
        }
        // Also what another load's request brought meanwhile.
        self.answer(key, &room, Some(before)).await;
    }

    /// The room of `key`, if the account is in it.
    fn room(&self, key: RoomKey) -> Option<Room> {
        let room = self.client.get_room(&self.keys.room_id(key)?)?;
        (room.state() == RoomState::Joined).then_some(room)
    }

    /// The commands known in `room`.
    async fn commands(&self, room: &Room) -> RoomCommands {
        let heard = self.heard(room.room_id());
        let bots = self.bots(room, &heard).await;
        RoomCommands::of(&heard.descriptions, &bots)
    }

    /// What was heard of `room`.
    fn heard(&self, room: &RoomId) -> Heard {
        locked(&self.heard).get(room).cloned().unwrap_or_default()
    }

    /// Sends the UI the commands known in `room`, unless they are what it was
    /// told `before`, and returns them.
    async fn answer(&self, key: RoomKey, room: &Room, before: Option<Told>) -> Told {
        let _turn = self.answering.lock().await;
        let told = Told {
            // Before the commands, so that they are no older than it says.
            listing: self.heard(room.room_id()).listing,
            commands: Arc::new(self.commands(room).await),
        };
        if before.as_ref() != Some(&told) {
            tracing::debug!(
                name: log_events::ACCOUNT_BOT_COMMANDS,
                commands = told.commands.offered().len()
            );
            let _gone = self.events.send(AccountEvent::BotCommands {
                room: key,
                commands: Arc::clone(&told.commands),
                listing: told.listing,
            });
        }
        told
    }

    /// Those who described commands in `room`, are joined to it and are not
    /// ignored: as the account's store has them, which sync keeps, and else as
    /// they were asked for.
    async fn bots(&self, room: &Room, heard: &Heard) -> HashMap<OwnedUserId, Bot> {
        let mut bots = HashMap::new();
        for user in people(&heard.descriptions) {
            if self.client.is_user_ignored(user).await {
                continue;
            }
            let name = match room.get_member_no_sync(user).await.ok().flatten() {
                Some(member) if *member.membership() == MembershipState::Join => {
                    member.display_name().and_then(|name| clean(name, NAME))
                }
                Some(_) => continue,
                None => match heard.members.get(user) {
                    Some(name) => name.clone(),
                    None => continue,
                },
            };
            let bot = Bot {
                key: self.keys.user(user),
                name: name.unwrap_or_else(|| Arc::from(user.as_str())),
            };
            bots.insert(user.clone(), bot);
        }
        bots
    }

    /// The time in milliseconds, on a clock that stood at [`FAILED_BACK`]
    /// when the account started.
    fn now(&self) -> u64 {
        let since = u64::try_from(self.started.elapsed().as_millis());
        since.unwrap_or(u64::MAX).saturating_add(FAILED_BACK)
    }

    /// Notes what came of asking for the commands of `room`.
    fn heard_of(&self, room: &RoomId, note: impl FnOnce(&mut Heard)) {
        let mut heard = locked(&self.heard);
        let of = heard.entry(room.to_owned()).or_default();
        note(of);
        if of.listing == Listing::Failed {
            of.asked = Some(self.now().saturating_sub(FAILED_BACK));
        }
    }

    /// Asks the homeserver for the commands described in `room`, if it is
    /// time.
    async fn ask(&self, room: &Room) {
        let id = room.room_id();
        let now = self.now();
        {
            let mut heard = locked(&self.heard);
            let of = heard.entry(id.to_owned()).or_default();
            if !packs_due(of.asked, now) {
                return;
            }
            of.asked = Some(now);
        }
        let wanted = [DESCRIPTION, UNSTABLE_DESCRIPTION]
            .map(|kind| (StateEventType::from(kind), "*".to_owned()));
        let Some(events) = self.state(id, wanted.to_vec(), 0).await else {
            // What was learnt before is kept.
            return self.heard_of(id, |of| of.listing = Listing::Failed);
        };
        let events = events.iter().map(String::as_str);
        // The state key orders them, so the server's order changes nothing.
        let descriptions: BTreeMap<(String, bool), Description> =
            events.filter_map(Description::of).collect();
        let descriptions: Arc<[Description]> = descriptions.into_values().collect();
        let mut unknown = Vec::new();
        for user in people(&descriptions).into_iter().take(COMMANDS) {
            if !matches!(room.get_member_no_sync(user).await, Ok(Some(_))) {
                unknown.push((StateEventType::RoomMember, user.to_string()));
            }
        }
        let members = if unknown.is_empty() {
            Some(BTreeMap::new())
        } else {
            let bots = unknown.len();
            let events = self.state(id, unknown, bots).await;
            events.map(|events| events.iter().filter_map(|json| member(json)).collect())
        };
        self.heard_of(id, |of| {
            of.descriptions = descriptions;
            of.listing = Listing::Failed;
            if let Some(members) = members {
                of.members = members;
                of.listing = Listing::Whole;
            }
        });
    }

    /// The state events of `room` that `wanted` names, from the homeserver;
    /// `bots` counts the member events among them, for the log.
    async fn state(
        &self,
        room: &RoomId,
        wanted: Vec<(StateEventType, String)>,
        bots: usize,
    ) -> Option<Vec<String>> {
        let config = RequestConfig::short_retry().timeout(TIMEOUT);
        let answer = self
            .client
            .send(request(room, wanted))
            .with_request_config(config)
            .await;
        let fault = answer.as_ref().err().map(|error| fault::cause(error));
        let Cause { why, status, code } = fault.unwrap_or_default();
        log_events::ended!(
            answer.is_ok(), debug | warn,
            name: log_events::ACCOUNT_BOT_COMMANDS_ASKED,
            bots,
            ok = answer.is_ok(),
            why,
            status,
            code
        );
        let answer = answer.ok()?;
        let events = answer.rooms.get(room).into_iter();
        let events = events.flat_map(|room| &room.required_state);
        Some(events.map(|raw| raw.json().get().to_owned()).collect())
    }
}

/// What the UI was told of a room.
#[derive(PartialEq, Eq)]
struct Told {
    commands: Arc<RoomCommands>,
    listing: Listing,
}

/// Those who described commands, each once.
fn people(descriptions: &[Description]) -> BTreeSet<&OwnedUserId> {
    descriptions.iter().map(|read| &read.bot).collect()
}

/// Whom the member event `json` says is joined, and their display name.
fn member(json: &str) -> Option<(OwnedUserId, Option<Arc<str>>)> {
    let event: Value = serde_json::from_str(json).ok()?;
    let content = event.get("content")?;
    if event.get("type")?.as_str()? != "m.room.member"
        || content.get("membership")?.as_str()? != "join"
    {
        return None;
    }
    let user = OwnedUserId::try_from(event.get("state_key")?.as_str()?).ok()?;
    let name = content.get("displayname").and_then(Value::as_str);
    Some((user, name.and_then(|name| clean(name, NAME))))
}

/// The one kind of request (D920): the state of `room` that `wanted` names.
fn request(room: &RoomId, wanted: Vec<(StateEventType, String)>) -> msc4186::Request {
    let mut subscription = msc4186::request::RoomSubscription::default();
    subscription.required_state = wanted;
    let mut request = msc4186::Request::new();
    request.conn_id = Some(CONNECTION.to_owned());
    request.timeout = Some(Duration::ZERO);
    // ruma's default would show the account as online.
    request.set_presence = PresenceState::Offline;
    request.room_subscriptions = [(room.to_owned(), subscription)].into();
    request
}

#[cfg(test)]
#[path = "bots_tests.rs"]
mod tests;
