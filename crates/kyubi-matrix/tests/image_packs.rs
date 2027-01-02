// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of stickers and custom emoji (D510 to D512) through a started
//! actor, against matrix-sdk's `MatrixMockServer`: which image packs a room
//! has and in what order, what the one request for the older-named ones asks
//! and how often, how a sticker, a custom emoji and a custom reaction reach
//! the UI, and what goes out for each. Every identifier is synthetic.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use kyubi_matrix::account::actor::{
    AccountEvent, AccountHandle as _, Busy, Command, Options, SendError, StickerSend, ToThread,
};
use kyubi_matrix::account::filter::TimelineClaims;
use kyubi_matrix::account::image_packs::{ImagePack, PackImage, Packs};
use kyubi_matrix::account::mentions::{DraftMention, DraftText, MentionTo};
use kyubi_matrix::account::rows::{FileKind, Keys, RowContent, RowKey, TimelineRow};
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::account::threads::ThreadCommand;
use matrix_sdk::ruma::event_id;
use matrix_sdk::test_utils::mocks::RoomRelationsResponseTemplate;
use matrix_sdk::test_utils::wiremock::{Request, Respond, ResponseTemplate};
use matrix_sdk_ui::spaces::SpaceService;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::actor_timelines::{Account, ROOM, STEP, create};

const OTHER: &str = "@carol:hs.test";
/// A room with a pack the account enabled for every room.
const ELSEWHERE: &str = "!elsewhere:hs.test";
/// The space the room is in.
const SPACE: &str = "!space:hs.test";
const WAVE: &str = "mxc://hs.test/wave";

/// The room list's two answers, and what the request for the older-named
/// packs is answered with.
///
/// An answer goes to the position it follows, as often as it is asked for:
/// opening a room drops the request that is under way, whose answer is then
/// never read.
#[derive(Clone)]
struct Server {
    first: Value,
    second: Value,
    /// Whether the second is given yet.
    told: Arc<AtomicBool>,
    older: Value,
}

impl Respond for Server {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body = serde_json::from_slice::<Value>(&request.body).unwrap_or_default();
        let pos = request.url.query_pairs().find(|(name, _)| name == "pos");
        let pos = pos.map(|(_, pos)| pos.into_owned());
        let answer = match (body["conn_id"].as_str(), pos.as_deref()) {
            (Some("room-list"), None) => Some(self.first.clone()),
            (Some("room-list"), Some("1")) if self.told.load(Ordering::Relaxed) => {
                Some(self.second.clone())
            }
            (Some("image-packs"), _) => Some(self.older.clone()),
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

fn state(kind: &str, key: &str, content: &Value) -> Value {
    json!({
        "type": kind,
        "state_key": key,
        "event_id": format!("${kind}{}:hs.test", key.replace([':', '!'], "")),
        "sender": OTHER,
        "origin_server_ts": 1,
        "content": content,
    })
}

fn event(kind: &str, id: &str, content: &Value) -> Value {
    json!({
        "type": kind,
        "event_id": id,
        "sender": OTHER,
        "origin_server_ts": 1_000,
        "content": content,
    })
}

/// A pack `name` with one picture for each of `images`.
fn pack(name: &str, images: &[(&str, &str)]) -> Value {
    let images: serde_json::Map<String, Value> = images
        .iter()
        .map(|(code, uri)| ((*code).to_owned(), json!({ "url": uri })))
        .collect();
    json!({ "images": images, "pack": { "display_name": name } })
}

/// The room, which has a pack, a sticker, a custom emoji and a custom
/// reaction, and then its space and another room.
fn server() -> Server {
    let mut room = pack(
        "The room's",
        &[("bad", "https://hs.test/x"), ("a:b c", "mxc://hs.test/abc")],
    );
    room["images"]["wave"] = json!({
        "url": WAVE,
        "body": "someone  waves",
        "info": { "w": 64, "h": 48, "size": 900, "mimetype": "image/png", "name": "IMG_1.png" },
    });
    let timeline = [
        event(
            "m.sticker",
            "$sticker:hs.test",
            &json!({
                "body": "a cat waves",
                "url": "mxc://hs.test/cat",
                "info": { "w": 256, "h": 128 },
            }),
        ),
        event(
            "m.room.message",
            "$emoji:hs.test",
            &json!({
                "msgtype": "m.text",
                "body": ":wave: hi",
                "format": "org.matrix.custom.html",
                "formatted_body": format!(
                    "<img data-mx-emoticon src='{WAVE}' alt=':wave:'>\
                     <img data-mx-emoticon src='{WAVE}'>\
                     <img src='mxc://hs.test/plain' alt='a picture'>\
                     <img data-mx-emoticon src='https://hs.test/x'> hi"
                ),
            }),
        ),
        event(
            "m.reaction",
            "$reaction:hs.test",
            &json!({
                "m.relates_to": {
                    "rel_type": "m.annotation", "event_id": "$emoji:hs.test", "key": WAVE,
                },
            }),
        ),
    ];
    let mut space = state("m.room.create", "", &json!({ "type": "m.space" }));
    space["content"]["room_version"] = json!("11");
    let child = json!({ "via": ["hs.test"] });
    let first = json!({
        "pos": "1",
        "lists": { "all_rooms": { "count": 1 } },
        "rooms": {
            ROOM: {
                "name": "Packs",
                "initial": true,
                "required_state": [create(), state("m.room.image_pack", "", &room)],
                "timeline": timeline,
            },
        },
        "extensions": { "account_data": { "global": [
            {
                "type": "im.ponies.user_emotes",
                "content": pack("", &[("mine", "mxc://hs.test/mine")]),
            },
            {
                "type": "im.ponies.emote_rooms",
                "content": { "rooms": { ELSEWHERE: { "on": {} }, "!gone:hs.test": { "": {} } } },
            },
        ] } },
    });
    // The harness opens the room that is listed first.
    let second = json!({
        "pos": "2",
        "lists": { "all_rooms": { "count": 3 } },
        "rooms": {
            ELSEWHERE: {
                "name": "Elsewhere",
                "initial": true,
                "required_state": [create()],
            },
            SPACE: {
                "name": "Space",
                "initial": true,
                "required_state": [
                    space,
                    state("m.room.name", "", &json!({ "name": "Space" })),
                    state("m.space.child", ROOM, &child),
                    state("m.room.image_pack", "", &json!({
                        "images": { "wave": { "url": WAVE } },
                        "pack": { "usage": ["sticker"] },
                    })),
                ],
            },
        },
    });
    let mut on = pack("Enabled", &[("wave", WAVE), ("both", "mxc://hs.test/both")]);
    on["images"]["wave"]["usage"] = json!(["emoticon"]);
    let off = pack("Not enabled", &[("off", "mxc://hs.test/off")]);
    Server {
        first,
        second,
        told: Arc::default(),
        older: json!({
            "pos": "1",
            "rooms": {
                ELSEWHERE: { "required_state": [
                    state("im.ponies.room_emotes", "on", &on),
                    state("im.ponies.room_emotes", "off", &off),
                ] },
            },
        }),
    }
}

async fn start(name: &str) -> Account {
    // The rest is told once the room is listed: the actor may take two answers
    // before it says a word, and what it says until then is not kept.
    let server = server();
    let options = Options::default();
    let mut account = Account::start_over(name, server.clone(), options, async |_| {}).await;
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
    server.told.store(true, Ordering::Relaxed);
    account.until(|account| !account.spaces.is_empty()).await;
    account.settle().await;
    account
}

/// Asks for the room's packs and gives the answers, `count` at least.
async fn load(account: &mut Account, count: usize) -> Vec<Vec<ImagePack>> {
    account.packs.clear();
    account.command(Command::LoadImagePacks {
        room: account.room,
        drawn: false,
    });
    account.until(|account| account.packs.len() >= count).await;
    account.settle().await;
    std::mem::take(&mut account.packs)
}

/// The names of `packs`, with their pictures.
fn names(packs: &[ImagePack]) -> Vec<(Option<&str>, Vec<&str>)> {
    packs
        .iter()
        .map(|pack| {
            let codes = pack.images.iter().map(|image| &*image.shortcode);
            (pack.name.as_deref(), codes.collect())
        })
        .collect()
}

fn row<'a>(account: &'a Account, text: &str) -> &'a TimelineRow {
    let mut rows = account.rows.iter();
    rows.find(|row| matches!(&row.content, RowContent::Message { body, .. } if body == text))
        .expect("the message's row")
}

/// The bodies of the requests that sent an event of `kind`, once `count`
/// came.
async fn sent(account: &Account, kind: &str, count: usize) -> Vec<Value> {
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

/// The account's own pack first, then the enabled one, the room's and its
/// space's, once the homeserver was asked for what goes by the older names;
/// and it is asked once, for that alone, by nobody who is online.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_s_packs_are_listed_the_nearest_first() {
    let mut account = start("packs").await;
    let answers = load(&mut account, 2).await;
    let own = (None, vec!["mine"]);
    let enabled = (Some("Enabled"), vec!["both", "wave"]);
    let room = (Some("The room's"), vec!["abc", "wave"]);
    let space = (Some("Space"), vec!["wave"]);
    assert_eq!(answers.len(), 2, "what is held, and what was asked for");
    assert_eq!(
        names(&answers[0]),
        [own.clone(), room.clone(), space.clone()]
    );
    let after = [own, enabled, room, space];
    assert_eq!(names(&answers[1]), after);
    let packs = &answers[1];
    assert!(packs[0].own && !packs[1].own);
    let uses = |pack: usize, image: usize| {
        let image = &packs[pack].images[image];
        (image.emoji, image.sticker)
    };
    assert_eq!(uses(1, 0), (true, true), "nothing says what it is for");
    assert_eq!(uses(1, 1), (true, false), "the image says it");
    assert_eq!(uses(3, 0), (false, true), "the pack says it");
    assert_eq!(&*packs[2].images[1].description, "someone waves");
    assert_eq!(&*packs[2].images[0].description, "abc");

    let again = load(&mut account, 1).await;
    assert_eq!(again.len(), 1, "nobody was asked again");
    assert_eq!(names(&again[0]), after);
    let requests = account.server.server().received_requests().await;
    let asked: Vec<(String, Value)> = requests
        .unwrap_or_default()
        .iter()
        .map(|r| (r.url.query().unwrap_or("").to_owned(), r.body.clone()))
        .filter_map(|(query, body)| Some((query, serde_json::from_slice(&body).ok()?)))
        .filter(|(_, body): &(String, Value)| body["conn_id"] == "image-packs")
        .collect();
    let [(query, body)] = &asked[..] else {
        panic!("one request, not {}", asked.len());
    };
    assert!(query.contains("set_presence=offline"), "{query}");
    let older = json!({ "required_state": [["im.ponies.room_emotes", "*"]], "timeline_limit": 0 });
    assert_eq!(
        body,
        &json!({
            "conn_id": "image-packs",
            "room_subscriptions": { ROOM: older, SPACE: older, ELSEWHERE: older },
        })
    );
    account.stop().await;
}

/// A room that asks while another room's request for the same packs is on its
/// way learns of them from that one: here the room whose pack is enabled
/// everywhere, which the first request names too.
#[tokio::test(flavor = "multi_thread")]
async fn rooms_that_share_packs_share_the_request() {
    let mut account = start("packs-shared").await;
    // The room and its space aside, there is the one.
    let elsewhere = |account: &Account| {
        let mut listed = account.listed.iter();
        listed
            .find(|e| e.room != account.room && e.name != "Space")
            .map(|e| e.room)
    };
    account.until(|account| elsewhere(account).is_some()).await;
    let other = elsewhere(&account).expect("it is listed");
    for room in [account.room, other] {
        account.command(Command::LoadImagePacks { room, drawn: true });
    }
    let enabled = |packs: &[ImagePack]| packs.iter().any(|p| p.name.as_deref() == Some("Enabled"));
    account
        .until(|account| {
            let theirs = account.other_packs.last();
            account.packs.last().is_some_and(|packs| enabled(packs))
                && theirs.is_some_and(|(room, packs)| *room == other && enabled(packs))
        })
        .await;
    account.settle().await;
    let requests = account.server.server().received_requests().await;
    let requests = requests.unwrap_or_default().into_iter();
    let asked: Vec<Value> = requests
        .filter_map(|r| serde_json::from_slice(&r.body).ok())
        .filter(|body: &Value| body["conn_id"] == "image-packs")
        .collect();
    let times = asked.iter().filter(|body| {
        let rooms = &body["room_subscriptions"];
        rooms.get(ELSEWHERE).is_some()
    });
    assert_eq!(times.count(), 1, "nobody asks twice: {}", asked.len());
    account.stop().await;
}

/// An account that is not connected answers from its store and asks nothing,
/// so that it asks as soon as it is: a request that fails counts for ten
/// minutes.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_that_is_away_does_not_ask() {
    let account = start("packs-away").await;
    let (events, mut answers) = tokio::sync::mpsc::unbounded_channel();
    let keys = Keys::default();
    let room = account.client.rooms().into_iter().next().expect("a room");
    let room = keys.room(room.room_id());
    let spaces = Arc::new(SpaceService::new(account.client.clone()).await);
    let mut packs = Packs::new(
        account.client.clone(),
        keys,
        spaces,
        events,
        Busy::default(),
    );
    let asked = async || {
        let requests = account.server.server().received_requests().await;
        let requests = requests.unwrap_or_default().into_iter();
        let bodies = requests.filter_map(|r| serde_json::from_slice::<Value>(&r.body).ok());
        bodies.filter(|b| b["conn_id"] == "image-packs").count()
    };
    packs.load(room, false, false);
    let first = tokio::time::timeout(STEP, answers.recv()).await;
    assert!(matches!(first, Ok(Some(AccountEvent::ImagePacks { .. }))));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(asked().await, 0, "it is away");
    packs.load(room, false, true);
    tokio::time::timeout(STEP, async {
        while asked().await == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("it asks once it is back");
    packs.stop().await;
    account.stop().await;
}

/// A sticker is a message with an image; a custom emoji and a custom
/// reaction are the same small picture as the pack's; and no `Debug` shows
/// an address.
#[tokio::test(flavor = "multi_thread")]
async fn stickers_and_custom_emoji_reach_the_rows() {
    let mut account = start("picture-rows").await;
    let packs = load(&mut account, 2).await.pop().expect("the packs");
    let wave = &packs[2].images[1];
    let sticker = row(&account, "a cat waves");
    let source = sticker.source.as_deref().expect("its source");
    let image = source.image.expect("its image");
    assert!(image.sticker && !image.captioned);
    assert_eq!(image.size, Some((256, 128)));
    let file = source.file.as_ref().expect("its file");
    assert_eq!((file.kind, &*file.name), (FileKind::Image, "a cat waves"));

    let message = row(&account, ":wave: hi");
    let source = message.source.as_deref().expect("its source");
    let [emoji] = &source.emoji[..] else {
        panic!("one picture, not {}", source.emoji.len());
    };
    assert_eq!(&*emoji.uri, WAVE);
    assert_eq!(emoji.preview, wave.picture);
    let [reaction] = &message.reactions[..] else {
        panic!("one reaction");
    };
    assert_eq!(reaction.image, Some(wave.picture));
    let shown = format!("{packs:?} {wave:?} {emoji:?} {reaction:?} {file:?}");
    assert!(
        !shown.contains("mxc://") && !shown.contains("wave"),
        "{shown}"
    );
    account.stop().await;
}

/// Sends `image` as a sticker and gives the answer.
async fn sticker(
    account: &mut Account,
    image: &PackImage,
    answers: Option<RowKey>,
    send_as: SendAs,
    notify: bool,
) -> Result<(), SendError> {
    let (done, answer) = oneshot::channel();
    let target = Target {
        acct: account.handle.acct(),
        room: account.room,
    };
    account.command(Command::SendSticker(StickerSend {
        send_as,
        room: account.room,
        target,
        thread: None,
        answers,
        image: Box::new(image.clone()),
        notify,
        confirmed: false,
        done,
    }));
    account.answer(answer).await
}

/// A sticker goes out with the picture's address, its description and its
/// stated size, and nothing else of what the pack says; answering a message
/// it says so and whom that notifies, and in a thread that it is in it.
/// Through another account's panel it does not go out at all.
#[tokio::test(flavor = "multi_thread")]
async fn a_sticker_goes_out_with_what_it_needs_alone() {
    let mut account = start("sticker-sent").await;
    let packs = load(&mut account, 2).await.pop().expect("the packs");
    let wave = packs[2].images[1].clone();
    let me = SendAs::new(account.handle.acct());
    let content = json!({
        "body": "someone waves",
        "info": { "w": 64, "h": 48, "size": 900, "mimetype": "image/png" },
        "url": WAVE,
    });
    sticker(&mut account, &wave, None, me, true)
        .await
        .expect("queued");
    let message = row(&account, ":wave: hi").key;
    // The bell of the answer decides whether it mentions who wrote the
    // message (D695).
    for notify in [true, false] {
        sticker(&mut account, &wave, Some(message), me, notify)
            .await
            .expect("queued");
    }
    let went = sent(&account, "m.sticker", 3).await;
    assert_eq!(went[0], content);
    let mut answer = content.clone();
    answer["m.relates_to"] = json!({ "m.in_reply_to": { "event_id": "$emoji:hs.test" } });
    answer["m.mentions"] = json!({ "user_ids": [OTHER] });
    assert_eq!(went[1], answer);
    answer["m.mentions"] = json!({});
    assert_eq!(went[2], answer);

    let (done, thread) = oneshot::channel();
    account.command(Command::Threads(ThreadCommand::Resolve {
        room: account.room,
        row: message,
        done,
    }));
    let thread = account.answer(thread).await.expect("the thread's key");
    account.command(Command::Threads(ThreadCommand::Open {
        room: account.room,
        thread,
    }));
    account.settle().await;
    let (done, queued) = oneshot::channel();
    let target = Target {
        acct: account.handle.acct(),
        room: account.room,
    };
    account.command(Command::SendSticker(StickerSend {
        send_as: me,
        room: account.room,
        target,
        thread: Some(ToThread {
            thread,
            confirmed: false,
        }),
        answers: None,
        image: Box::new(wave.clone()),
        notify: true,
        confirmed: false,
        done,
    }));
    account.answer(queued).await.expect("queued");
    let went = sent(&account, "m.sticker", 4).await;
    let relation = &went[3]["m.relates_to"];
    assert_eq!(relation["rel_type"], "m.thread");
    assert_eq!(relation["event_id"], "$emoji:hs.test");

    let stranger = SendAs::new(kyubi_matrix::storage::AcctId::new_random());
    let refused = sticker(&mut account, &wave, None, stranger, true).await;
    assert!(matches!(refused, Err(SendError::Refused(_))), "{refused:?}");
    account.settle().await;
    assert_eq!(sent(&account, "m.sticker", 4).await.len(), 4);
    account.stop().await;
}

/// A custom emoji goes out as the picture the specification gives, and a
/// custom reaction as the address alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_custom_emoji_goes_out_in_a_message_and_as_a_reaction() {
    let mut account = start("emoji-sent").await;
    let (room, acct) = (account.room, account.handle.acct());
    let send_as = SendAs::new(acct);
    let body = DraftText {
        text: "hi :wave:".to_owned(),
        mentions: vec![DraftMention {
            range: 3..9,
            to: MentionTo::Emoji(WAVE.to_owned()),
        }],
        ..DraftText::default()
    };
    let (done, queued) = oneshot::channel();
    account.command(Command::SendText {
        send_as,
        room,
        body,
        done,
    });
    account.answer(queued).await.expect("queued");
    let went = sent(&account, "m.room.message", 1).await;
    assert_eq!(went[0]["body"], "hi :wave:");
    assert_eq!(
        went[0]["formatted_body"],
        format!(
            "hi <img data-mx-emoticon src=\"{WAVE}\" alt=\":wave:\" title=\":wave:\" height=\"32\">"
        )
    );
    assert_eq!(went[0]["m.mentions"], json!({}));

    let (done, queued) = oneshot::channel();
    account.command(Command::React {
        send_as,
        room,
        thread: None,
        row: row(&account, "a cat waves").key,
        target: Target { acct, room },
        key: WAVE.to_owned(),
        confirmed: false,
        done,
    });
    account.answer(queued).await.expect("queued");
    let went = sent(&account, "m.reaction", 1).await;
    assert_eq!(
        went[0],
        json!({ "m.relates_to": {
            "rel_type": "m.annotation", "event_id": "$sticker:hs.test", "key": WAVE,
        } })
    );
    account.stop().await;
}
