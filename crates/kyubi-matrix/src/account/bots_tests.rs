// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of how a command's description is read, and of what a command is
//! sent as: what a bot wrote is cut to size, and what Kyubi does not know is
//! said to be unknown rather than guessed at. Which commands a room offers is
//! tested in `tests/bots.rs`.

use std::collections::HashMap;
use std::sync::Arc;

use matrix_sdk::ruma::{event_id, owned_user_id};
use serde_json::{Map, Value, json};

use super::{
    Argument, Bot, BotCommand, CHOICES, Description, FAILED_BACK, INVOCATION, Invocation, Kind,
    NAME, Named, Names, PARAMETERS, Resolved, RoomCommands, Schema, TEXT, UNSTABLE_DESCRIPTION,
    UserKey, default, member, names, packs_due, schema,
};

/// The description with `content`, as its event gives it.
fn read(content: &Value) -> Option<Description> {
    read_of("@bot:hs.test", content)
}

/// The same of `bot`'s.
fn read_of(bot: &str, content: &Value) -> Option<Description> {
    let event = json!({
        "type": UNSTABLE_DESCRIPTION,
        "state_key": "k",
        "sender": bot,
        "content": content,
    });
    Description::of(&event.to_string()).map(|(_, read)| read)
}

fn primitive(kind: &str) -> Value {
    json!({ "schema_type": "primitive", "type": kind })
}

fn literal(value: &Value) -> Value {
    json!({ "schema_type": "literal", "value": value })
}

fn text(text: &str) -> Argument {
    Argument::Text(Arc::from(text))
}

#[test]
fn a_description_is_read_as_one_short_line() {
    let read = read(&json!({
        "command": "rooms  add",
        "description": { "m.text": [
            { "mimetype": "text/html", "body": "<b>no</b>" },
            { "body": " Adds\na\u{7}  \u{202e}ro\u{200b}om\u{3164} " },
        ] },
        "hide_invocation": true,
        "parameters": [{
            "key": "--a key=x",
            "schema": primitive("string"),
            "description": { "m.text": [{ "body": "é".repeat(3 * TEXT) }] },
            "optional": true,
            "static_default_value": "two\nlines",
        }],
    }))
    .expect("a description");
    assert_eq!(&*read.name, "rooms  add", "it is sent as it was published");
    assert_eq!(read.typed.as_deref(), Some("rooms-add"));
    assert_eq!(read.description.as_deref(), Some("Adds a room"));
    assert!(read.hidden);
    let [key] = &read.parameters[..] else {
        panic!("one parameter");
    };
    assert_eq!((&*key.key, &*key.typed), ("--a key=x", "a-key-x"));
    let description = key.description.as_deref().expect("a description");
    assert_eq!(description.chars().count(), TEXT);
    assert!(key.optional && key.schema == Some(Schema::One(Kind::Text)));
    assert_eq!(key.default, Ok(Some(text("two lines"))));
}

#[test]
fn a_name_that_cannot_be_typed_has_no_typed_form() {
    let typed = |name: &str| read(&json!({ "command": name })).and_then(|read| read.typed);
    assert_eq!(typed("ping").as_deref(), Some("ping"));
    for name in [
        "",
        " \n",
        "ping@bot",
        "/ping",
        "pi\u{200b}ng",
        "pi\u{34f}ng",
        "\u{3164}ping",
        "ping\u{1d173}",
        "pi\u{202e}ng",
    ] {
        assert_eq!(typed(name), None, "{name:?}");
    }
    assert_eq!(typed("größe").as_deref(), Some("größe"));
}

/// Neither has a command of a bot whose localpart cannot be typed behind an
/// `@`, as old servers let them be.
#[test]
fn a_bot_that_cannot_be_typed_has_no_command() {
    let typed = |bot: &str| read_of(bot, &json!({ "command": "ping" })).map(|read| read.typed);
    for bot in ["@gate:hs.test", "@GATE!:hs.test:8448", "@gäte:hs.test"] {
        assert_eq!(typed(bot), Some(Some("ping".into())), "{bot}");
    }
    for bot in [
        "@gate x:hs.test",
        "@@gate:hs.test",
        "@ga\u{3164}te:hs.test",
        "@ga\u{200b}te:hs.test",
        "@/gate:hs.test",
        "@:hs.test",
    ] {
        assert!(matches!(typed(bot), None | Some(None)), "{bot:?}");
    }
}

/// A fixed value is shown as it is sent; one that would be shown as another
/// makes its parameter one that Kyubi cannot fill.
#[test]
fn a_fixed_value_is_shown_as_it_is_sent() {
    for value in ["red", "sea green", "größe", &"x".repeat(NAME), ""] {
        let read = schema(&literal(&json!(value))).expect("a type");
        let [Kind::Literal { value: sent, label }] = read.kinds() else {
            panic!("a fixed value");
        };
        assert_eq!((sent, &**label), (&text(value), value));
    }
    for value in [
        " red",
        "red ",
        "sea  green",
        "a\nb",
        "re\u{200b}d",
        "\u{202e}red",
        &"x".repeat(NAME + 1),
    ] {
        assert_eq!(schema(&literal(&json!(value))), None, "{value:?}");
        let either = json!({ "schema_type": "union",
            "variants": [primitive("integer"), literal(&json!(value))] });
        assert_eq!(schema(&either), None, "{value:?}");
    }
}

/// A list that could not be read is asked for again after half a minute, and
/// one that was after ten.
#[test]
fn a_failure_waits_half_a_minute() {
    let now = FAILED_BACK + 5;
    let back = now - FAILED_BACK;
    assert!(!packs_due(Some(back), now + 29_999));
    assert!(packs_due(Some(back), now + 30_000));
    assert!(!packs_due(Some(now), now + 30_000));
}

/// A required parameter is filled by its place, so its key need not be one
/// that can be typed; an optional one is a flag, and is left out without.
#[test]
fn a_key_is_typed_only_where_it_is_a_flag() {
    let one = |key: &str, optional: bool| json!({ "key": key, "schema": primitive("string"), "optional": optional });
    let shown = |parameters: Value| {
        let read = read(&json!({ "command": "a", "parameters": parameters })).expect("read");
        let kept = read.kept().expect("it is shown");
        let typed = kept
            .iter()
            .map(|one| (one.key.to_string(), one.typed.to_string()));
        typed.collect::<Vec<_>>()
    };
    let pair = |key: &str, typed: &str| (key.to_owned(), typed.to_owned());
    assert_eq!(
        shown(json!([
            one("größe", false),
            one("--", false),
            one("max_lines", true)
        ])),
        [
            pair("größe", "gr----e"),
            pair("--", ""),
            pair("max_lines", "max-lines")
        ]
    );
    assert_eq!(
        shown(json!([
            one("größe", true),
            one("имя", true),
            one("a.b", true)
        ])),
        [pair("größe", "gr----e"), pair("a.b", "a-b")]
    );
    // Two keys that are typed alike are one key twice.
    let twice = json!({ "command": "a", "parameters": [one("a_b", true), one("a.b", false)] });
    assert!(read(&twice).expect("read").kept().is_none());
}

/// What is written means the command it was written for: Kyubi's own keeps
/// the bare name, and of two bots with one localpart the server tells.
#[test]
fn a_command_is_written_as_shortly_as_it_is_told_apart() {
    let command = |bot: u64, bot_id: &str, typed: &str| BotCommand {
        bot: UserKey(bot),
        bot_id: Arc::from(bot_id),
        bot_name: Arc::from("A bot"),
        name: Arc::from(typed),
        typed: Arc::from(typed),
        description: None,
        parameters: [].into(),
        hidden: false,
    };
    let all = RoomCommands::from(vec![
        command(1, "@helper:a.test", "ban"),
        command(1, "@helper:a.test", "lists"),
        command(2, "@helper:b.test", "ban"),
        command(3, "@keeper:b.test", "ban"),
    ]);
    let forms: Vec<Option<String>> = (0..=4).map(|at| all.written(true, at)).collect();
    let some = |text: &str| Some(text.to_owned());
    assert_eq!(forms[0], some("ban@helper:a.test"));
    // Kyubi has no `lists` here, whatever it has besides.
    assert_eq!(all.written(false, 1), some("lists"));
    assert_eq!(forms[1], some("lists@helper"));
    assert_eq!(forms[2], some("ban@helper:b.test"));
    assert_eq!(forms[3], some("ban@keeper"));
    assert_eq!(forms[4], None);
    let means = |own, name, bot| all.resolve(own, name, bot);
    assert!(matches!(means(true, "ban", None), Resolved::Own));
    assert!(matches!(means(false, "ban", None), Resolved::Ambiguous));
    assert!(matches!(
        means(true, "ban", Some("helper")),
        Resolved::Ambiguous
    ));
    assert!(matches!(
        means(true, "ban", Some("helper:b.test")),
        Resolved::Bot(2)
    ));
    assert!(matches!(means(false, "lists", None), Resolved::Bot(1)));
    for (name, bot) in [
        ("ban", "nobody"),
        ("ban", "helper:c.test"),
        ("ban", ""),
        ("lists", "keeper"),
    ] {
        assert!(
            matches!(means(false, name, Some(bot)), Resolved::Unknown),
            "{name}@{bot}"
        );
    }
    assert!(matches!(means(false, "kick", None), Resolved::Unknown));
}

/// What the menu writes is read back as the command it was written for,
/// also among bots whose IDs would be mistaken for one another's, and with
/// commands beside it that are not offered.
#[test]
fn what_is_written_reads_back() {
    let bots = [
        "@gate:hs.test",
        "@@gate:hs.test",
        "@gate x:hs.test",
        "@gate:hs.test:8448",
        "@GATE:hs.test",
        "@gate/x:hs.test",
        "@x:y.test",
        "@gone:hs.test",
    ];
    let unknown = json!([{ "key": "a", "schema": primitive("colour") }]);
    let contents = [
        json!({ "command": "ban", "parameters": unknown }),
        json!({ "command": "ban" }),
        json!({ "command": "Ban" }),
        json!({ "command": "a b" }),
    ];
    let all = bots.iter().flat_map(|bot| {
        let contents = contents.iter();
        contents.filter_map(|content| read_of(bot, content))
    });
    let all: Vec<Description> = all.collect();
    let mut joined = HashMap::new();
    for read in all.iter().filter(|read| read.bot.localpart() != "gone") {
        let bot = Bot {
            key: UserKey(1),
            name: Arc::from("A bot"),
        };
        joined.insert(read.bot.clone(), bot);
    }
    let list = RoomCommands::of(&all, &joined);
    let mut bots: Vec<&str> = list.offered().map(|(_, c)| &*c.bot_id).collect();
    bots.dedup();
    let typable = [
        "@gate:hs.test",
        "@gate:hs.test:8448",
        "@GATE:hs.test",
        "@gate/x:hs.test",
        "@x:y.test",
    ];
    assert_eq!(bots, typable);
    assert_eq!(list.offered().len(), typable.len() * 3);
    for own in [true, false] {
        for (at, command) in list.offered() {
            let written = list.written(own, at).expect("it is offered");
            let (name, bot) = written
                .split_once('@')
                .map_or((&*written, None), |(name, bot)| (name, Some(bot)));
            assert_eq!(name, &*command.typed);
            assert!(
                list.resolve(own, name, bot) == Resolved::Bot(at),
                "{written}"
            );
        }
    }
}

#[test]
fn what_makes_no_sense_is_no_description() {
    let key = |key: &str| json!([{ "key": key, "schema": primitive("string") }]);
    let many: Vec<Value> = (0..=PARAMETERS)
        .map(|n| json!({ "key": n.to_string(), "schema": primitive("string") }))
        .collect();
    for content in [
        json!([]),
        json!({}),
        json!({ "command": 7 }),
        json!({ "command": "x".repeat(NAME + 1) }),
        json!({ "command": "a", "parameters": {} }),
        json!({ "command": "a", "parameters": ["b"] }),
        json!({ "command": "a", "parameters": [{ "schema": primitive("string") }] }),
        json!({ "command": "a", "parameters": key(&"x".repeat(NAME + 1)) }),
        json!({ "command": "a", "parameters": many }),
    ] {
        assert!(read(&content).is_none(), "{content}");
    }
    let bare = json!({ "type": "m.room.name", "state_key": "", "sender": "@bot:hs.test",
        "content": { "command": "a" } });
    assert!(Description::of(&bare.to_string()).is_none());
    assert!(Description::of("{").is_none());
}

#[test]
fn every_type_of_the_proposal_is_read() {
    for (name, kind) in [
        ("string", Kind::Text),
        ("integer", Kind::Integer),
        ("boolean", Kind::Boolean),
        ("user_id", Kind::User),
        ("server_name", Kind::ServerName),
        ("room_alias", Kind::RoomAlias),
        ("room_id", Kind::Room),
        ("event_id", Kind::Event),
    ] {
        assert!(
            schema(&primitive(name)) == Some(Schema::One(kind)),
            "{name}"
        );
    }
    let labelled = json!({ "schema_type": "literal", "value": 5, "label": " Five\n" });
    let choices = json!([labelled, literal(&json!("a b")), literal(&json!(true))]);
    let union = json!({ "schema_type": "union", "variants": choices });
    let kinds: Arc<[Kind]> = [
        (Argument::Integer(5), "Five"),
        (text("a b"), "a b"),
        (Argument::Boolean(true), "true"),
    ]
    .into_iter()
    .map(|(value, label)| Kind::Literal {
        value,
        label: Arc::from(label),
    })
    .collect();
    assert_eq!(schema(&union), Some(Schema::AnyOf(Arc::clone(&kinds))));
    let list = |items: &Value| schema(&json!({ "schema_type": "array", "items": items }));
    assert_eq!(list(&union), Some(Schema::Many(kinds)));
    let users = list(&primitive("user_id")).expect("a list");
    assert_eq!(users, Schema::Many([Kind::User].into()));
}

#[test]
fn a_type_kyubi_does_not_know_is_not_guessed_at() {
    let union = |variants: &Value| json!({ "schema_type": "union", "variants": variants });
    let list = |items: &Value| json!({ "schema_type": "array", "items": items });
    let text = primitive("string");
    let many: Vec<&Value> = std::iter::repeat_n(&text, CHOICES + 1).collect();
    for unknown in [
        json!("string"),
        json!({ "type": "string" }),
        primitive("colour"),
        union(&json!([])),
        union(&json!([text, primitive("colour")])),
        union(&json!([union(&json!([text]))])),
        union(&json!([list(&text)])),
        union(&json!(many)),
        list(&list(&text)),
        literal(&json!({ "type": "room_id" })),
        literal(&json!(1.5)),
        literal(&json!(1_u64 << 53)),
        literal(&json!("x".repeat(TEXT + 1))),
    ] {
        assert!(schema(&unknown).is_none(), "{unknown}");
    }
}

/// A person or a room as typed.
fn typed<K>(text: &str) -> Named<K> {
    Named::Typed(text.into())
}

#[test]
fn a_default_is_of_its_type_or_none() {
    let of = |kind: &str, value: Value| default(&schema(&primitive(kind)).expect("a type"), &value);
    let largest = (1_i64 << 53) - 1;
    assert_eq!(
        of("integer", json!(-largest)),
        Some(Argument::Integer(-largest))
    );
    assert_eq!(of("boolean", json!(false)), Some(Argument::Boolean(false)));
    assert_eq!(of("string", json!("")), Some(text("")));
    assert_eq!(
        of("server_name", json!("hs.test:80")),
        Some(text("hs.test:80"))
    );
    let user = Some(Argument::User(typed("@a:hs.test")));
    assert_eq!(of("user_id", json!("@a:hs.test")), user);
    let alias = Some(Argument::RoomAlias(typed("#a:hs.test")));
    assert_eq!(of("room_alias", json!("#a:hs.test")), alias);
    let room = json!({ "type": "room_id", "id": "!r:hs.test", "via": ["hs.test", 3] });
    let link = "https://matrix.to/#/!r:hs.test?via=hs.test";
    assert_eq!(
        of("room_id", room.clone()),
        Some(Argument::Room(typed(link)))
    );
    let mut event = room.clone();
    event["event_id"] = json!("$e:hs.test");
    let Some(Argument::Event(link)) = of("event_id", event.clone()) else {
        panic!("a link to the event");
    };
    assert!(names(&link).event);
    for (kind, value) in [
        ("integer", json!(largest + 1)),
        ("integer", json!("1")),
        ("integer", json!(1.5)),
        ("boolean", json!("true")),
        ("string", json!(1)),
        ("server_name", json!("a b")),
        ("user_id", json!("a")),
        ("room_alias", json!("!r:hs.test")),
        ("room_id", json!("!r:hs.test")),
        ("room_id", event),
        ("event_id", room),
    ] {
        assert_eq!(of(kind, value.clone()), None, "{kind}: {value}");
    }
    let choices = json!([
        primitive("string"),
        primitive("user_id"),
        literal(&json!("a"))
    ]);
    let union = json!({ "schema_type": "union", "variants": choices });
    let list = schema(&json!({ "schema_type": "array", "items": union })).expect("a list");
    let read = default(&list, &json!(["a", "@a:hs.test"]));
    let user = Argument::User(typed("@a:hs.test"));
    assert_eq!(read, Some(Argument::Many([text("a"), user].into())));
    assert_eq!(default(&list, &json!(["a", 1])), None);
    assert_eq!(default(&list, &json!("a")), None);
}

#[test]
fn a_text_names_what_it_is_or_links_to() {
    let none = Names::default();
    let room = Names { room: true, ..none };
    for (text, want) in [
        ("@a:hs.test", Names { user: true, ..none }),
        (
            "https://matrix.to/#/@a:hs.test",
            Names { user: true, ..none },
        ),
        ("matrix:u/a:hs.test", Names { user: true, ..none }),
        (
            "#a:hs.test",
            Names {
                room_alias: true,
                ..none
            },
        ),
        (
            "matrix:r/a:hs.test",
            Names {
                room_alias: true,
                ..none
            },
        ),
        ("!a:hs.test", room),
        ("https://matrix.to/#/!a:hs.test?via=hs.test", room),
        (
            "https://matrix.to/#/!a:hs.test/$e:hs.test",
            Names {
                event: true,
                ..none
            },
        ),
        // Which room it is in is not known by its ID.
        ("https://matrix.to/#/%23a:hs.test/$e:hs.test", none),
        (
            "hs.test",
            Names {
                server_name: true,
                ..none
            },
        ),
        ("two words", none),
        ("", none),
    ] {
        assert_eq!(names(text), want, "{text}");
    }
}

/// A message mentions the bot alone; a hidden command has no text; and the
/// thread is the only thing said beside.
#[test]
fn an_invocation_says_what_it_needs_and_no_more() {
    let bot = owned_user_id!("@bot:hs.test");
    let arguments: Map<String, Value> = [("who".to_owned(), json!("@carol:hs.test"))]
        .into_iter()
        .collect();
    let command = json!({ "command": "rooms add", "arguments": { "who": "@carol:hs.test" } });
    let sent = |invocation: Invocation| {
        assert!(!format!("{invocation:?}").contains("carol"));
        let (raw, kind) = invocation.into_raw().expect("JSON");
        (
            kind,
            serde_json::from_str::<Value>(raw.json().get()).expect("JSON"),
        )
    };
    let shown = Invocation::new(
        &bot,
        "rooms add",
        arguments.clone(),
        Some("/rooms-add Carol"),
    );
    let mut content = json!({
        "msgtype": "m.text",
        "body": "/rooms-add Carol",
        "m.mentions": { "user_ids": ["@bot:hs.test"] },
    });
    content[INVOCATION] = command.clone();
    assert_eq!(sent(shown), ("m.room.message".to_owned(), content));
    let (root, newest) = (event_id!("$root:hs.test"), event_id!("$new:hs.test"));
    let hidden = Invocation::new(&bot, "rooms add", arguments, None).in_thread(root, newest);
    let mut content = json!({
        "m.mentions": { "user_ids": ["@bot:hs.test"] },
        "m.relates_to": {
            "rel_type": "m.thread",
            "event_id": "$root:hs.test",
            "is_falling_back": true,
            "m.in_reply_to": { "event_id": "$new:hs.test" },
        },
    });
    content[INVOCATION] = command;
    let kind = "org.matrix.msc4391.command_invocation".to_owned();
    assert_eq!(sent(hidden), (kind, content));
}

#[test]
fn only_a_joined_member_counts() {
    let event = |membership: &str| {
        json!({
            "type": "m.room.member",
            "state_key": "@bot:hs.test",
            "content": { "membership": membership, "displayname": "A\nbot" },
        })
        .to_string()
    };
    let (user, name) = member(&event("join")).expect("joined");
    assert_eq!(
        (user.as_str(), name.as_deref()),
        ("@bot:hs.test", Some("A bot"))
    );
    assert!(member(&event("leave")).is_none() && member(&event("invite")).is_none());
}
