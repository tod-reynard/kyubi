// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of bots' commands (D920) through a started actor, against
//! matrix-sdk's `MatrixMockServer`: which commands a room offers, what is
//! asked for them and how often, and what goes out for one. Every identifier
//! is synthetic.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_matrix::account::actor::{
    AccountEvent, AccountHandle as _, Busy, Command, Options, SendError,
};
use kyubi_matrix::account::bots::{
    Argument, BotCommand, BotCommandSend, Bots, Kind, Listing, Named, Schema,
};
use kyubi_matrix::account::filter::TimelineClaims;
use kyubi_matrix::account::rows::{Keys, RowContent, UserKey};
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::account::threads::{ThreadCommand, ThreadKey};
use matrix_sdk::ruma::events::room::member::MembershipState;
use matrix_sdk::ruma::{event_id, user_id};
use matrix_sdk::test_utils::mocks::RoomRelationsResponseTemplate;
use matrix_sdk::test_utils::wiremock::{Request, Respond, ResponseTemplate};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::actor_timelines::{Account, ROOM, STEP, create};

pub(crate) const KNOWN: &str = "@helper:hs.test";
const UNKNOWN: &str = "@keeper:hs.test";
const GONE: &str = "@gone:hs.test";
const ODD: &str = "@gate x:hs.test";
const UNSTABLE: &str = "org.matrix.msc4391.command_description";
pub(crate) const INVOCATION: &str = "org.matrix.msc4391.command";
pub(crate) const HIDDEN: &str = "org.matrix.msc4391.command_invocation";

/// The room, whose list says that one bot is joined, and what the requests
/// for commands and for members are answered with.
#[derive(Clone, Default)]
pub(crate) struct Server(Arc<Mutex<Now>>);

/// What the server does next.
#[derive(Default)]
pub(crate) struct Now {
    /// Which of the two requests is refused: that for the commands, and that
    /// for the members.
    refuses: [bool; 2],
    /// The next answer to the account's sync.
    pub(crate) sync: Option<Value>,
    /// What the bots describe, where it is not [`descriptions`].
    descriptions: Option<Vec<Value>>,
}

impl Server {
    pub(crate) fn now(&self) -> std::sync::MutexGuard<'_, Now> {
        self.0.lock().expect("one test")
    }
}

impl Respond for Server {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body = serde_json::from_slice::<Value>(&request.body).unwrap_or_default();
        let pos = request.url.query_pairs().find(|(name, _)| name == "pos");
        let pos = pos.map(|(_, pos)| pos.into_owned());
        let wanted = &body["room_subscriptions"][ROOM]["required_state"];
        let state = |events: Vec<Value>| json!({ "pos": "1", "rooms": { ROOM: { "required_state": events } } });
        let mut now = self.now();
        let of_members = wanted[0][0] == "m.room.member";
        if body["conn_id"] == "bot-commands" && now.refuses[usize::from(of_members)] {
            return ResponseTemplate::new(403)
                .set_body_json(json!({ "errcode": "M_FORBIDDEN", "error": "no" }));
        }
        let answer = match (body["conn_id"].as_str(), pos.as_deref()) {
            (Some("room-list"), Some(_)) => now.sync.take(),
            (Some("room-list"), None) => Some(json!({
                "pos": "1",
                "lists": { "all_rooms": { "count": 1 } },
                "rooms": { ROOM: {
                    "name": "Bots",
                    "initial": true,
                    "required_state": [create(), member(KNOWN, "join", "The\nhelper")],
                    "timeline": [{
                        "type": "m.room.message",
                        "event_id": "$first:hs.test",
                        "sender": KNOWN,
                        "origin_server_ts": 1_000,
                        "content": { "msgtype": "m.text", "body": "first" },
                    }],
                } },
            })),
            (Some("bot-commands"), _) if of_members => Some(state(vec![
                member(UNKNOWN, "join", "Keeper"),
                member(GONE, "leave", "Gone"),
                member(ODD, "join", "Odd"),
            ])),
            (Some("bot-commands"), _) => {
                let described = now.descriptions.clone();
                Some(state(described.unwrap_or_else(descriptions)))
            }
            _ => None,
        };
        match answer {
            Some(body) => ResponseTemplate::new(200).set_body_json(body),
            None => ResponseTemplate::new(200)
                .set_body_json(json!({ "pos": pos.as_deref().unwrap_or("1") }))
                .set_delay(Duration::from_millis(50)),
        }
    }
}

fn state(kind: &str, key: &str, sender: &str, content: &Value) -> Value {
    json!({
        "type": kind,
        "state_key": key,
        "event_id": format!("${}:hs.test", key.replace([':', '@'], "")),
        "sender": sender,
        "origin_server_ts": 1,
        "content": content,
    })
}

fn member(user: &str, membership: &str, name: &str) -> Value {
    let content = json!({ "membership": membership, "displayname": name });
    state("m.room.member", user, user, &content)
}

/// What the bots described, in no order.
fn descriptions() -> Vec<Value> {
    let primitive = |kind: &str| json!({ "schema_type": "primitive", "type": kind });
    let unknown = json!({ "schema_type": "primitive", "type": "colour" });
    let command = |name: &str| json!({ "command": name });
    let with = |name: &str, parameters: Value| json!({ "command": name, "parameters": parameters });
    vec![
        state(UNSTABLE, "f", UNKNOWN, &command("ban")),
        state(UNSTABLE, "j", ODD, &command("open")),
        state(UNSTABLE, "e", KNOWN, &command("rooms-add")),
        state(
            UNSTABLE,
            "d",
            KNOWN,
            &with(
                "ban",
                json!([
                    { "key": "who", "schema": primitive("user_id") },
                    { "key": "tint", "schema": unknown, "optional": true },
                    {
                        "key": "days",
                        "schema": primitive("integer"),
                        "optional": true,
                        "static_default_value": 4321,
                    },
                ]),
            ),
        ),
        state(UNSTABLE, "c", GONE, &command("lost")),
        state(UNSTABLE, "b", KNOWN, &command("a@b")),
        state(
            "m.bot.command_description",
            "a",
            KNOWN,
            &command("rooms add"),
        ),
        state(
            UNSTABLE,
            "g",
            KNOWN,
            &with("paint", json!([{ "key": "tint", "schema": unknown }])),
        ),
        state(
            UNSTABLE,
            "z",
            KNOWN,
            &json!({ "command": "wipe", "hide_invocation": true }),
        ),
        state(
            UNSTABLE,
            "h",
            KNOWN,
            &with(
                "wait",
                json!([{
                    "key": "days",
                    "schema": primitive("integer"),
                    "static_default_value": "7",
                }]),
            ),
        ),
        state(
            UNSTABLE,
            "i",
            KNOWN,
            &with(
                "twice",
                json!([
                    { "key": "a", "schema": primitive("string") },
                    { "key": "a", "schema": primitive("string") },
                ]),
            ),
        ),
    ]
}

async fn start(name: &str) -> Account {
    start_on(name, Server::default()).await
}

pub(crate) async fn start_on(name: &str, server: Server) -> Account {
    start_with(name, server, Options::default()).await
}

/// The same with `options`.
pub(crate) async fn start_with(name: &str, server: Server, options: Options) -> Account {
    let mut account = Account::start_over(name, server, options, async |_| {}).await;
    account
        .server
        .mock_room_state_encryption()
        .ignore_access_token()
        .plain()
        .mount()
        .await;
    account
        .server
        .mock_room_relations()
        .ignore_access_token()
        .ok(RoomRelationsResponseTemplate::default())
        .mount()
        .await;
    account
        .server
        .mock_room_send()
        .ignore_access_token()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    account.open(TimelineClaims::none()).await;
    account.settle().await;
    account
}

/// Asks for the room's commands and gives the answers, `count` at least.
async fn load(account: &mut Account, count: usize) -> Vec<(Vec<BotCommand>, Listing)> {
    account.bot_commands.clear();
    account.command(Command::LoadBotCommands { room: account.room });
    account
        .until(|account| account.bot_commands.len() >= count)
        .await;
    account.settle().await;
    let answers = std::mem::take(&mut account.bot_commands).into_iter();
    let offered = answers.map(|(commands, listing)| {
        let offered = commands.offered().map(|(_, command)| command.clone());
        (offered.collect(), listing)
    });
    offered.collect()
}

/// The requests for commands and their bots: each its query and its body.
async fn asked(account: &Account) -> Vec<(String, Value)> {
    let requests = account.server.server().received_requests().await;
    requests
        .unwrap_or_default()
        .iter()
        .filter_map(|r| {
            let body = serde_json::from_slice::<Value>(&r.body).ok()?;
            let query = r.url.query().unwrap_or("").to_owned();
            (body["conn_id"] == "bot-commands").then_some((query, body))
        })
        .collect()
}

/// The commands of the bots that are in the room, in the order of their
/// state keys, whatever order the server has: of two that are typed alike
/// the first, and none that cannot be typed or filled in.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_offers_the_commands_of_the_bots_in_it() {
    let mut account = start("bots-offered").await;
    let answers = load(&mut account, 2).await;
    let nothing = (Vec::new(), Listing::Awaited);
    assert_eq!(answers[0], nothing, "nobody was asked yet");
    let (commands, listing) = &answers[1];
    assert_eq!(*listing, Listing::Whole);
    let list: Vec<(&str, &str, &str)> = commands
        .iter()
        .map(|c| (&*c.bot_id, &*c.name, &*c.typed))
        .collect();
    assert_eq!(
        list,
        [
            (KNOWN, "rooms add", "rooms-add"),
            (KNOWN, "ban", "ban"),
            (UNKNOWN, "ban", "ban"),
            (KNOWN, "wipe", "wipe"),
        ]
    );
    let names: Vec<&str> = commands.iter().map(|c| &*c.bot_name).collect();
    assert_eq!(names, ["The helper", "The helper", "Keeper", "The helper"]);
    assert_eq!(commands[0].bot, commands[1].bot);
    assert_ne!(commands[1].bot, commands[2].bot);
    let [who, days] = &commands[1].parameters[..] else {
        panic!("two parameters: {commands:?}");
    };
    assert!(&*who.key == "who" && !who.optional && who.schema == Schema::One(Kind::User));
    assert!(&*days.key == "days" && days.optional);
    assert_eq!(days.default, Some(Argument::Integer(4321)));
    let shown = format!("{commands:?} {who:?} {days:?}");
    for text in ["helper", "rooms", "ban", "who", "4321"] {
        assert!(!shown.contains(text), "{shown}");
    }
    let again = load(&mut account, 1).await;
    assert_eq!(again, answers[1..], "it is the same, and said once");
    account.stop().await;
}

/// The homeserver is asked for the descriptions, and then for the bots that
/// the store does not know; once, for that alone, by nobody who is online.
#[tokio::test(flavor = "multi_thread")]
async fn the_homeserver_is_asked_for_little_and_once() {
    let mut account = start("bots-asked").await;
    let answers = load(&mut account, 2).await;
    let listings: Vec<Listing> = answers.iter().map(|(_, listing)| *listing).collect();
    assert_eq!(listings, [Listing::Awaited, Listing::Whole]);
    let again = load(&mut account, 1).await;
    assert_eq!((again.len(), again[0].1), (1, Listing::Whole), "once");
    let asked = asked(&account).await;
    let bodies: Vec<&Value> = asked.iter().map(|(_, body)| body).collect();
    let body = |state: Value| {
        json!({
            "conn_id": "bot-commands",
            "room_subscriptions": { ROOM: { "required_state": state, "timeline_limit": 0 } },
        })
    };
    let descriptions = body(json!([["m.bot.command_description", "*"], [UNSTABLE, "*"]]));
    let members = body(json!([
        ["m.room.member", ODD],
        ["m.room.member", GONE],
        ["m.room.member", UNKNOWN]
    ]));
    assert_eq!(bodies, [&descriptions, &members]);
    for (query, _) in &asked {
        assert!(query.contains("set_presence=offline"), "{query}");
    }
    account.stop().await;
}

/// An account that is not connected asks nothing, so that it asks as soon as
/// it is; and a homeserver that does not answer is not said to have.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_that_is_away_does_not_ask() {
    let account = start("bots-away").await;
    let (events, mut answers) = tokio::sync::mpsc::unbounded_channel();
    let keys = Keys::default();
    let room = account.client.rooms().into_iter().next().expect("a room");
    let room = keys.room(room.room_id());
    let mut bots = Bots::new(account.client.clone(), keys, events, Busy::default());
    let mut listing = async || {
        let answer = tokio::time::timeout(STEP, answers.recv()).await;
        match answer.expect("an answer").expect("the sender lives") {
            AccountEvent::BotCommands { listing, .. } => listing,
            _ => panic!("another event"),
        }
    };
    bots.load(room, false);
    assert_eq!(listing().await, Listing::Awaited);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(asked(&account).await.is_empty(), "it is away");
    bots.load(room, true);
    let first = listing().await;
    assert_eq!(first, Listing::Awaited, "what is known comes first");
    assert_eq!(listing().await, Listing::Whole, "it asks once it is back");
    bots.stop().await;
    account.stop().await;
}

/// The key of the person who wrote the room's message.
pub(crate) fn helper(account: &Account) -> UserKey {
    let message = account.rows.iter().find_map(|row| match &row.content {
        RowContent::Message { body, .. } if body == "first" => row.sender.as_ref(),
        _ => None,
    });
    *message.expect("the message's sender")
}

/// The command of the joined bot that is typed as `typed`, once the room's
/// commands were read.
async fn known(account: &mut Account, typed: &str) -> BotCommand {
    let answers = load(account, 1).await;
    let (commands, _) = answers.last().expect("an answer");
    let mut of_it = commands.iter().filter(|command| &*command.bot_id == KNOWN);
    let command = of_it.find(|command| &*command.typed == typed);
    command.expect("it is offered").clone()
}

/// Sends the bot's command "rooms add", or "wipe" for one that goes without
/// a message, with `arguments` and gives the answer.
async fn send(
    account: &mut Account,
    send_as: SendAs,
    thread: Option<ThreadKey>,
    arguments: Vec<(&str, Argument)>,
    hidden: bool,
) -> Result<(), SendError> {
    let typed = if hidden { "wipe" } else { "rooms-add" };
    let command = known(account, typed).await;
    assert_eq!(command.hidden, hidden);
    send_command(account, send_as, thread, arguments, command).await
}

async fn send_command(
    account: &mut Account,
    send_as: SendAs,
    thread: Option<ThreadKey>,
    arguments: Vec<(&str, Argument)>,
    command: BotCommand,
) -> Result<(), SendError> {
    let (done, answer) = oneshot::channel();
    account.command(Command::SendToBot(BotCommandSend {
        send_as,
        room: account.room,
        target: Target {
            acct: account.handle.acct(),
            room: account.room,
        },
        thread,
        bot: command.bot,
        name: command.name,
        parameters: command.parameters,
        arguments: arguments
            .into_iter()
            .map(|(key, value)| (key.into(), value))
            .collect(),
        body: "/rooms-add".to_owned(),
        hidden: command.hidden,
        confirmed: false,
        button: None,
        done,
    }));
    account.answer(answer).await
}

/// The bodies of the requests that sent an event of `kind`, once `count`
/// came.
pub(crate) async fn sent(account: &Account, kind: &str, count: usize) -> Vec<Value> {
    let part = format!("/send/{kind}/");
    let seen = async || {
        let requests = account.server.server().received_requests().await;
        let requests = requests.unwrap_or_default().into_iter();
        let sent = requests.filter(|r| r.url.path().contains(&part));
        sent.map(|r| serde_json::from_slice(&r.body).expect("JSON"))
            .collect::<Vec<Value>>()
    };
    tokio::time::timeout(STEP, async {
        loop {
            let sent = seen().await;
            if sent.len() >= count {
                return sent;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the event reaches the homeserver")
}

/// A person or a room as typed.
fn typed<K>(text: &str) -> Named<K> {
    Named::Typed(text.into())
}

/// Each value goes out as its type has it, and the message mentions the bot
/// and nobody else, whoever a value names.
#[tokio::test(flavor = "multi_thread")]
async fn a_command_goes_out_as_a_message_for_the_bot() {
    let mut account = start("bots-sent").await;
    let me = SendAs::new(account.handle.acct());
    let event = "https://matrix.to/#/!far:hs.test/$e:hs.test?via=far.test";
    let arguments = vec![
        ("text", Argument::Text("a b".into())),
        ("count", Argument::Integer(-3)),
        ("really", Argument::Boolean(true)),
        (
            "who",
            Argument::User(typed("https://matrix.to/#/@carol:hs.test")),
        ),
        ("helper", Argument::User(Named::Key(helper(&account)))),
        ("address", Argument::RoomAlias(typed("#a:hs.test"))),
        ("far", Argument::Room(typed("!far:hs.test"))),
        ("here", Argument::Room(Named::Key(account.room))),
        ("event", Argument::Event(event.into())),
        (
            "list",
            Argument::Many([Argument::Integer(1), Argument::Text("two".into())].into()),
        ),
    ];
    send(&mut account, me, None, arguments, false)
        .await
        .expect("queued");
    let mut went = sent(&account, "m.room.message", 1).await;
    let here = went[0][INVOCATION]["arguments"]["here"].take();
    assert_eq!(
        (&here["type"], &here["id"]),
        (&json!("room_id"), &json!(ROOM))
    );
    let mut content = json!({
        "msgtype": "m.text",
        "body": "/rooms-add",
        "m.mentions": { "user_ids": [KNOWN] },
    });
    content[INVOCATION] = json!({
        "command": "rooms add",
        "arguments": {
            "text": "a b",
            "count": -3,
            "really": true,
            "who": "@carol:hs.test",
            "helper": KNOWN,
            "address": "#a:hs.test",
            "far": { "type": "room_id", "id": "!far:hs.test", "via": [] },
            "here": null,
            "event": {
                "type": "event_id",
                "id": "!far:hs.test",
                "event_id": "$e:hs.test",
                "via": ["far.test"],
            },
            "list": [1, "two"],
        },
    });
    assert_eq!(went[0], content);
    account
        .until(|account| {
            let mut rows = account.rows.iter();
            rows.any(|row| {
                matches!(&row.content, RowContent::Message { body, .. } if body == "/rooms-add")
            })
        })
        .await;
    account.stop().await;
}

/// A hidden command is no message, and in a thread both kinds are in it.
#[tokio::test(flavor = "multi_thread")]
async fn a_command_goes_out_hidden_and_in_a_thread() {
    let mut account = start("bots-thread").await;
    let me = SendAs::new(account.handle.acct());
    send(&mut account, me, None, Vec::new(), true)
        .await
        .expect("queued");
    let command = json!({ "command": "rooms add", "arguments": {} });
    let wipe = json!({ "command": "wipe", "arguments": {} });
    let mut hidden = json!({ "m.mentions": { "user_ids": [KNOWN] } });
    hidden[INVOCATION] = wipe;
    assert_eq!(sent(&account, HIDDEN, 1).await, [hidden.clone()]);

    let first = account
        .rows
        .iter()
        .find(|row| matches!(&row.content, RowContent::Message { body, .. } if body == "first"));
    let row = first.expect("the message's row").key;
    let (done, thread) = oneshot::channel();
    account.command(Command::Threads(ThreadCommand::Resolve {
        room: account.room,
        row,
        done,
    }));
    let thread = account.answer(thread).await.expect("the thread's key");
    account.command(Command::Threads(ThreadCommand::Open {
        room: account.room,
        thread,
    }));
    account.settle().await;
    for hidden in [true, false] {
        send(&mut account, me, Some(thread), Vec::new(), hidden)
            .await
            .expect("queued");
    }
    let went = sent(&account, HIDDEN, 2).await;
    let relation = &went[1]["m.relates_to"];
    assert_eq!(relation["rel_type"], "m.thread");
    assert_eq!(relation["event_id"], "$first:hs.test");
    assert_eq!(relation["is_falling_back"], true);
    let went = sent(&account, "m.room.message", 1).await;
    assert_eq!(went[0]["m.relates_to"]["event_id"], "$first:hs.test");
    assert_eq!(went[0]["m.mentions"], hidden["m.mentions"]);
    assert_eq!(went[0][INVOCATION], command);
    account.stop().await;
}

/// What names nothing is not sent, and nothing goes out through another
/// account's panel.
#[tokio::test(flavor = "multi_thread")]
async fn a_command_that_names_nothing_is_not_sent() {
    let mut account = start("bots-refused").await;
    let me = SendAs::new(account.handle.acct());
    let nothing = [
        Argument::User(Named::Key(UserKey(u64::MAX))),
        Argument::User(Named::Typed("carol".into())),
        // The room has no address.
        Argument::RoomAlias(Named::Key(account.room)),
        Argument::Room(Named::Typed("#a:hs.test".into())),
        Argument::Event("!far:hs.test".into()),
        Argument::Integer(1 << 53),
        Argument::Many([Argument::Many([].into())].into()),
    ];
    for argument in nothing {
        let refused = send(&mut account, me, None, vec![("a", argument)], false).await;
        assert!(matches!(refused, Err(SendError::NotNamed)), "{refused:?}");
    }
    let stranger = SendAs::new(kyubi_matrix::storage::AcctId::new_random());
    let refused = send(&mut account, stranger, None, Vec::new(), true).await;
    assert!(matches!(refused, Err(SendError::Refused(_))), "{refused:?}");
    account.settle().await;
    for kind in ["m.room.message", HIDDEN] {
        assert_eq!(sent(&account, kind, 0).await.len(), 0, "{kind}");
    }
    account.stop().await;
}

/// Has the server give the account's sync `answer`, and waits until `met`
/// holds of it.
pub(crate) async fn synced(server: &Server, answer: Value, met: impl AsyncFn() -> bool) {
    server.now().sync = Some(answer);
    tokio::time::timeout(STEP, async {
        while !met().await {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the sync brings it");
}

/// What was read is asked for again when it is sent: a bot that left since,
/// or that the user ignores since, gets nothing, and neither does one whose
/// command is another by now.
#[tokio::test(flavor = "multi_thread")]
async fn a_command_is_not_sent_once_it_is_another() {
    let server = Server::default();
    let mut account = start_on("bots-changed", server.clone()).await;
    let me = SendAs::new(account.handle.acct());
    let command = known(&mut account, "wipe").await;
    let with_message = BotCommand {
        hidden: false,
        ..command.clone()
    };
    let of_nobody = BotCommand {
        name: "Wipe".into(),
        ..command.clone()
    };
    let ban = known(&mut account, "ban").await;
    let with_less = BotCommand {
        parameters: ban.parameters[..1].into(),
        ..ban
    };
    for other in [with_message, of_nobody, with_less] {
        let refused = send_command(&mut account, me, None, Vec::new(), other).await;
        assert!(matches!(refused, Err(SendError::BotChanged)), "{refused:?}");
    }

    let ignored = json!({ "pos": "2", "extensions": { "account_data": { "global": [
        { "type": "m.ignored_user_list", "content": { "ignored_users": { KNOWN: {} } } },
    ] } } });
    let client = account.client.clone();
    let bot = user_id!("@helper:hs.test");
    synced(&server, ignored, async || client.is_user_ignored(bot).await).await;
    let refused = send_command(&mut account, me, None, Vec::new(), command.clone()).await;
    assert!(matches!(refused, Err(SendError::BotChanged)), "{refused:?}");
    let answers = load(&mut account, 1).await;
    let (commands, listing) = answers.last().expect("an answer");
    assert_eq!(*listing, Listing::Whole);
    assert!(commands.iter().all(|command| &*command.bot_id == UNKNOWN));

    let nobody = json!({ "pos": "3", "extensions": { "account_data": { "global": [
        { "type": "m.ignored_user_list", "content": { "ignored_users": {} } },
    ] } } });
    synced(&server, nobody, async || !client.is_user_ignored(bot).await).await;
    assert_eq!(known(&mut account, "wipe").await, command);
    let left = json!({ "pos": "4", "rooms": { ROOM: {
        "required_state": [member(KNOWN, "leave", "The helper")],
    } } });
    let room = client.rooms().into_iter().next().expect("a room");
    let gone = async || {
        let member = room.get_member_no_sync(bot).await.ok().flatten();
        member.is_none_or(|member| *member.membership() == MembershipState::Leave)
    };
    synced(&server, left, gone).await;
    let refused = send_command(&mut account, me, None, Vec::new(), command).await;
    assert!(matches!(refused, Err(SendError::BotChanged)), "{refused:?}");
    account.settle().await;
    for kind in ["m.room.message", HIDDEN] {
        assert_eq!(sent(&account, kind, 0).await.len(), 0, "{kind}");
    }
    account.stop().await;
}

/// A list of which either half could not be read is not said to be whole, and
/// what was read of it is offered. It is not asked for again at once.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_that_was_not_read_is_said_to_be_missing() {
    for (refuses, offers) in [([true, false], 0), ([false, true], 3)] {
        let server = Server::default();
        server.now().refuses = refuses;
        let mut account = start_on("bots-failed", server.clone()).await;
        let answers = load(&mut account, 2).await;
        let (commands, listing) = answers.last().expect("an answer");
        assert_eq!((commands.len(), *listing), (offers, Listing::Failed));
        let before = asked(&account).await.len();
        server.now().refuses = [false; 2];
        let again = load(&mut account, 1).await;
        assert_eq!(again.last(), answers.last());
        assert_eq!(asked(&account).await.len(), before);
        account.stop().await;
    }
}

/// One bot with more commands than are looked at leaves room for another's,
/// and those who left the room take no place of those in it.
#[tokio::test(flavor = "multi_thread")]
async fn one_bot_does_not_fill_the_menu() {
    let server = Server::default();
    let many = |bot: &'static str, key: &'static str, count: usize| {
        let name = move |n: usize| json!({ "command": format!("{key}{n:03}") });
        (0..count).map(move |n| state(UNSTABLE, &format!("{key}{n:03}"), bot, &name(n)))
    };
    let described = many(GONE, "a", 600).chain(many(KNOWN, "b", 150));
    server.now().descriptions = Some(described.chain(many(UNKNOWN, "c", 2)).collect());
    let mut account = start_on("bots-many", server).await;
    let answers = load(&mut account, 2).await;
    let (commands, _) = answers.last().expect("an answer");
    let of = |bot| commands.iter().filter(|c| &*c.bot_id == bot).count();
    assert_eq!((of(KNOWN), of(UNKNOWN), commands.len()), (100, 2, 102));
    account.stop().await;
}
