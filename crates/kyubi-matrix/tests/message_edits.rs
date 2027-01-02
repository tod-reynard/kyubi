// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of editing and deleting messages (D250) through a started
//! actor, against matrix-sdk's `MatrixMockServer`: what an edit of a text, of
//! an emote and of a caption sends and what of the message it keeps, that a
//! deletion redacts, and that a message the account may not change is
//! refused before a request. Every identifier is synthetic.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_core::attachment::NameMode;
use kyubi_matrix::account::actor::{
    AccountHandle as _, Command, Options, RestartBounds, SendError,
};
use kyubi_matrix::account::attachments::{Attachment, AttachmentSend};
use kyubi_matrix::account::drafts::{Answers, Draft, DraftCommand, DraftPlace, FoundReply};
use kyubi_matrix::account::edits::{Change, ChangeMessage, Done, Place, RedactRights, Replaces};
use kyubi_matrix::account::filter::TimelineClaims;
use kyubi_matrix::account::held::What;
use kyubi_matrix::account::mentions::{DraftMention, DraftText, MentionTo};
use kyubi_matrix::account::previews::PlayAnswer;
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::{RoomKey, RowContent, RowKey, SendState, TimelineRow};
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::account::threads::{ThreadCommand, ThreadKey};
use kyubi_matrix::storage::AcctId;
use matrix_sdk::Client;
use matrix_sdk::QueueWedgeError;
use matrix_sdk::ruma::events::AnyMessageLikeEventContent;
use matrix_sdk::ruma::events::room::message::RoomMessageEventContent;
use matrix_sdk::ruma::{
    MilliSecondsSinceUnixEpoch, OwnedTransactionId, TransactionId, event_id, room_id,
};
use matrix_sdk::store::{QueuedRequestKind, SerializableEventContent};
use matrix_sdk::test_utils::mocks::RoomRelationsResponseTemplate;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, Respond, ResponseTemplate};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::actor_timelines::{Account, ROOM, STEP, create};

pub(crate) const ME: &str = "@alice:hs.test";
const OTHER: &str = "@carol:hs.test";

/// The answers of the room list's connection, in order; then nothing new.
#[derive(Clone, Default)]
pub(crate) struct Queue(Arc<Mutex<VecDeque<Value>>>);

impl Queue {
    pub(crate) fn push(&self, answer: Value) {
        self.0.lock().expect("the queue").push_back(answer);
    }
}

impl Respond for Queue {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let room_list = serde_json::from_slice::<Value>(&request.body)
            .is_ok_and(|body| body["conn_id"] == "room-list");
        let next = room_list
            .then(|| self.0.lock().ok().and_then(|mut queue| queue.pop_front()))
            .flatten();
        match next {
            Some(body) => ResponseTemplate::new(200).set_body_json(body),
            None => ResponseTemplate::new(200)
                .set_body_json(json!({ "pos": "2" }))
                .set_delay(Duration::from_millis(50)),
        }
    }
}

/// Power levels under which `ME` stands at `mine` and redacting another's
/// message takes 50.
fn levels(id: &str, mine: u64) -> Value {
    json!({
        "type": "m.room.power_levels",
        "state_key": "",
        "event_id": id,
        "sender": OTHER,
        "origin_server_ts": 1,
        "content": { "users": { OTHER: 100, ME: mine }, "redact": 50 },
    })
}

fn message(id: &str, sender: &str, content: &Value) -> Value {
    json!({
        "type": "m.room.message",
        "event_id": id,
        "sender": sender,
        "origin_server_ts": 1_000,
        "content": content,
    })
}

/// The room with one message of each kind, all `ME`'s but the last.
fn first() -> Value {
    let timeline = [
        message(
            "$text:hs.test",
            ME,
            &json!({
                "msgtype": "m.text",
                "body": "a text",
                "m.mentions": { "user_ids": [OTHER] },
            }),
        ),
        message(
            "$emote:hs.test",
            ME,
            &json!({ "msgtype": "m.emote", "body": "an emote" }),
        ),
        message(
            "$image:hs.test",
            ME,
            &json!({
                "msgtype": "m.image",
                "body": "a caption",
                "filename": "flag.png",
                "url": "mxc://hs.test/flag",
            }),
        ),
        message(
            "$notice:hs.test",
            ME,
            &json!({ "msgtype": "m.notice", "body": "a notice" }),
        ),
        message(
            "$other:hs.test",
            OTHER,
            &json!({ "msgtype": "m.text", "body": "another's" }),
        ),
    ];
    json!({
        "pos": "1",
        "lists": { "all_rooms": { "count": 1 } },
        "rooms": {
            ROOM: {
                "name": "Edits",
                "initial": true,
                "required_state": [create(), levels("$levels:hs.test", 0)],
                "timeline": timeline,
            }
        },
    })
}

/// A started account whose room is open and that may send and redact.
pub(crate) async fn start(name: &str) -> (Account, Queue) {
    start_with(name, slow()).await
}

/// Bounds that keep what failed on the way from being sent again by itself
/// while a test runs (D320).
fn slow() -> Options {
    Options {
        restart_bounds: Some(RestartBounds {
            first_ms: 600_000,
            cap_ms: 600_000,
            wake_ms: 600_000,
        }),
        ..Options::default()
    }
}

/// [`start`] with `options`.
pub(crate) async fn start_with(name: &str, options: Options) -> (Account, Queue) {
    let (mut account, queue) = start_over(name, options, async |_| {}).await;
    account.open(TimelineClaims::none()).await;
    account.settle().await;
    (account, queue)
}

/// [`start`] with what `earlier` left in the store, and the room not open.
async fn start_over(
    name: &str,
    options: Options,
    earlier: impl AsyncFnOnce(&Client),
) -> (Account, Queue) {
    start_from(name, first(), options, earlier).await
}

/// [`start_over`] with the room list's first answer.
async fn start_from(
    name: &str,
    first: Value,
    options: Options,
    earlier: impl AsyncFnOnce(&Client),
) -> (Account, Queue) {
    let queue = Queue::default();
    queue.push(first);
    let account = Account::start_over(name, queue.clone(), options, earlier).await;
    account
        .server
        .mock_room_state_encryption()
        .ignore_access_token()
        .plain()
        .mount()
        .await;
    account
        .server
        .mock_room_send()
        .ignore_access_token()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    account
        .server
        .mock_room_relations()
        .ignore_access_token()
        .ok(RoomRelationsResponseTemplate::default())
        .mount()
        .await;
    Mock::given(method("PUT"))
        .and(path_regex(r"^/_matrix/client/v3/rooms/.*/redact/"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "event_id": "$redaction:hs.test" })),
        )
        .mount(account.server.server())
        .await;
    (account, queue)
}

/// The row whose message reads `text`.
pub(crate) fn row(account: &Account, text: &str) -> RowKey {
    account
        .rows
        .iter()
        .find(|row| matches!(&row.content, RowContent::Message { body, .. } if body == text))
        .expect("the message's row")
        .key
}

/// Asks for `change` of `place` as the account and gives the answer.
async fn change(account: &mut Account, place: Place, change: Change) -> Result<(), SendError> {
    let acct = account.handle.acct();
    let target = Target {
        acct,
        room: account.room,
    };
    change_as(account, SendAs::new(acct), target, place, change).await
}

async fn change_as(
    account: &mut Account,
    send_as: SendAs,
    target: Target,
    place: Place,
    change: Change,
) -> Result<(), SendError> {
    let (done, answer) = oneshot::channel();
    account.command(Command::ChangeMessage(ChangeMessage {
        send_as,
        target,
        place,
        change,
        done,
    }));
    account.answer(answer).await
}

fn place(account: &Account, text: &str) -> Place {
    Place {
        room: account.room,
        thread: None,
        row: row(account, text),
    }
}

/// The bodies of the requests whose path holds `part`, once `count` came.
pub(crate) async fn requests(account: &Account, part: &str, count: usize) -> Vec<(String, Value)> {
    tokio::time::timeout(STEP, async {
        loop {
            let seen = seen(account, part).await;
            if seen.len() >= count {
                return seen;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the requests reach the homeserver")
}

pub(crate) async fn seen(account: &Account, part: &str) -> Vec<(String, Value)> {
    let requests = account.server.server().received_requests().await;
    requests
        .unwrap_or_default()
        .iter()
        .filter(|r| r.url.path().contains(part))
        .map(|r| {
            (
                r.url.path().replace("%24", "$").replace("%3A", ":"),
                serde_json::from_slice(&r.body).unwrap_or(Value::Null),
            )
        })
        .collect()
}

const DELETE: Change = Change::Delete {
    confirmed: false,
    unsent: false,
    reason: None,
};

/// An edit to `text`, as Markdown.
fn edit(text: impl Into<DraftText>) -> Change {
    Change::Edit {
        text: text.into(),
        markdown: true,
    }
}

/// An edit replaces the message under its own kind, as Markdown, and keeps
/// what the user did not touch: the mentions, the emote, the file.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_keeps_what_the_user_did_not_touch() {
    let (mut account, _queue) = start("edits").await;
    let replaces = |account: &Account, text| {
        let key = row(account, text);
        let row = account.rows.iter().find(|r| r.key == key);
        row.and_then(|r| r.source.as_ref())
            .map(|source| source.replaces)
    };
    assert_eq!(replaces(&account, "a text"), Some(Replaces::Text));
    assert_eq!(replaces(&account, "an emote"), Some(Replaces::Emote));
    assert_eq!(replaces(&account, "a notice"), Some(Replaces::Nothing));

    for (n, old) in (1..).zip(["a text", "an emote", "a caption"]) {
        let place = place(&account, old);
        change(&mut account, place, edit(format!("**new** {n}")))
            .await
            .expect("the edit is queued");
    }
    let sent = requests(&account, "/send/m.room.message/", 3).await;
    for (n, ((_, content), target)) in (1..).zip(sent.iter().zip(["$text", "$emote", "$image"])) {
        assert_eq!(content["m.relates_to"]["rel_type"], "m.replace");
        assert_eq!(
            content["m.relates_to"]["event_id"],
            format!("{target}:hs.test")
        );
        let new = &content["m.new_content"];
        assert_eq!(new["body"], format!("**new** {n}"), "{content}");
        assert_eq!(new["formatted_body"], format!("<strong>new</strong> {n}"));
    }
    let new = |n: usize| &sent[n].1["m.new_content"];
    assert_eq!(new(0)["msgtype"], "m.text");
    assert_eq!(new(0)["m.mentions"]["user_ids"], json!([OTHER]));
    // Whom the message already mentioned is not told again.
    assert_eq!(sent[0].1["m.mentions"], json!({}));
    assert_eq!(new(1)["msgtype"], "m.emote");
    assert_eq!(new(2)["msgtype"], "m.image");
    assert_eq!(new(2)["url"], "mxc://hs.test/flag");
    assert_eq!(new(2)["filename"], "flag.png");
    account.stop().await;
}

/// A deletion redacts the message. Nothing leaves for a message the account
/// may not change: another's, a notice, a row that is gone, a command for
/// another account.
#[tokio::test(flavor = "multi_thread")]
async fn only_what_the_account_may_change_is_changed() {
    let (mut account, queue) = start("deletes").await;
    let own = RedactRights {
        own: true,
        others: false,
    };
    assert_eq!(account.rights, [own]);

    let edit = || edit("new");
    let others = place(&account, "another's");
    let notice = place(&account, "a notice");
    let gone = Place {
        row: RowKey(u64::MAX),
        ..others
    };
    let refused = change(&mut account, others, edit()).await;
    assert!(matches!(refused, Err(SendError::NotEditable)));
    let refused = change(&mut account, notice, edit()).await;
    assert!(matches!(refused, Err(SendError::NotEditable)));
    let refused = change(&mut account, others, DELETE).await;
    assert!(matches!(refused, Err(SendError::NotDeletable)));
    for what in [edit(), DELETE] {
        let refused = change(&mut account, gone, what).await;
        assert!(matches!(refused, Err(SendError::NoSuchRow)));
    }
    let text = place(&account, "a text");
    let stranger = AcctId::new_random();
    let elsewhere = Target {
        acct: stranger,
        room: account.room,
    };
    let send_as = SendAs::new(stranger);
    let refused = change_as(&mut account, send_as, elsewhere, text, DELETE).await;
    assert!(matches!(refused, Err(SendError::Refused(_))));
    account.settle().await;
    assert_eq!(seen(&account, "/redact/").await, []);
    assert_eq!(seen(&account, "/send/").await, []);

    change(&mut account, text, DELETE)
        .await
        .expect("the redaction is queued");
    let redacted = requests(&account, "/redact/", 1).await;
    let to = &redacted[0].0;
    assert!(to.contains("/redact/$text:hs.test/"), "{to}");
    // The row no longer shows the message, and it is not deleted twice.
    account.settle().await;
    let left = account.rows.iter().find(|r| r.key == text.row);
    let deleted =
        |r: &TimelineRow| matches!(&r.content, RowContent::Change(c) if c.is_deleted_message());
    assert!(left.is_none_or(deleted));
    assert!(change(&mut account, text, DELETE).await.is_err());

    // A moderator deletes another's message, and still does not edit it.
    queue.push(json!({
        "pos": "3",
        "rooms": { ROOM: { "required_state": [levels("$raised:hs.test", 50)] } },
    }));
    tokio::time::timeout(STEP, async {
        while account.rights.len() < 2 {
            account.settle().await;
        }
    })
    .await
    .expect("the new rights arrive");
    let all = RedactRights {
        own: true,
        others: true,
    };
    assert_eq!(account.rights, [own, all]);
    let refused = change(&mut account, others, edit()).await;
    assert!(matches!(refused, Err(SendError::NotEditable)));
    // The moderator's reason goes with it; the account's own had none.
    let why = Change::Delete {
        confirmed: false,
        unsent: false,
        reason: Some("off topic".to_owned()),
    };
    change(&mut account, others, why)
        .await
        .expect("the redaction is queued");
    let redacted = requests(&account, "/redact/", 2).await;
    assert!(redacted[1].0.contains("/redact/$other:hs.test/"));
    assert_eq!(redacted[0].1, json!({}));
    assert_eq!(redacted[1].1, json!({ "reason": "off topic" }));
    account.stop().await;
}

/// A settings route that has Markdown on in threads alone, and has
/// `writing.composer.confirm_send` ask there as `confirm` says.
fn in_threads(confirm: &'static str) -> RoomSettingsLookups {
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let value = |key: &String| match key.as_str() {
                "writing.composer.markdown" => Some(json!(lookup.facts.thread)),
                "writing.composer.confirm_send" if lookup.facts.thread => Some(json!(confirm)),
                "writing.composer.confirm_send" => Some(json!("never")),
                "writing.composer.read_only" => Some(json!(false)),
                _ => None,
            };
            let answer = lookup.keys.iter().map(value).collect();
            let _answered = lookup.reply.send(answer);
        }
    });
    route
}

/// The thread under "a text" opened, with its two replies loaded: its root's
/// row in the room, and the thread.
pub(crate) async fn open_thread(account: &mut Account) -> (RowKey, ThreadKey) {
    let room = account.room;
    let event = |id: &str, body: &str, thread: bool| {
        let mut content = json!({ "msgtype": "m.text", "body": body });
        if thread {
            content["m.relates_to"] =
                json!({ "rel_type": "m.thread", "event_id": "$text:hs.test" });
        }
        let mut event = message(id, ME, &content);
        event["room_id"] = json!(ROOM);
        event
    };
    let replies = json!({
        "chunk": [
            event("$second:hs.test", "second reply", true),
            event("$first:hs.test", "first reply", true),
        ],
    });
    // Before the answer with no relations that `start` gives.
    Mock::given(method("GET"))
        .and(path_regex("/relations/(%24|\\$)text(%3A|:)hs.test"))
        .respond_with(ResponseTemplate::new(200).set_body_json(replies))
        .with_priority(1)
        .mount(account.server.server())
        .await;
    Mock::given(method("GET"))
        .and(path_regex("/event/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(event(
            "$text:hs.test",
            "a text",
            false,
        )))
        .mount(account.server.server())
        .await;
    let root = row(account, "a text");
    let (done, resolved) = oneshot::channel();
    account.command(Command::Threads(ThreadCommand::Resolve {
        room,
        row: root,
        done,
    }));
    let thread = account.answer(resolved).await.expect("a thread's root");
    account.command(Command::Threads(ThreadCommand::Open { room, thread }));
    tokio::time::timeout(STEP, async {
        while reply(account, "second reply").is_none() {
            account.settle().await;
        }
    })
    .await
    .expect("the thread's rows arrive");
    (root, thread)
}

/// The row of the open thread that says `text`.
pub(crate) fn reply(account: &Account, text: &str) -> Option<RowKey> {
    let mut rows = account.thread_rows.iter();
    let found =
        rows.find(|r| matches!(&r.content, RowContent::Message { body, .. } if body == text));
    found.map(|r| r.key)
}

/// A row of a thread's timeline is changed through that timeline, by the
/// thread's settings, and a row of the room's is none of the thread's.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_s_row_is_changed() {
    let options = Options {
        room_settings: Some(in_threads("never")),
        ..slow()
    };
    let (mut account, _queue) = start_with("thread-edits", options).await;
    let room = account.room;
    let (root, thread) = open_thread(&mut account).await;
    let place_of = |row| Place {
        room,
        thread: Some(thread),
        row,
    };
    let refused = change(&mut account, place_of(root), DELETE).await;
    assert!(matches!(refused, Err(SendError::NoSuchRow)));
    let in_room = place(&account, "a text");
    let refused = change(&mut account, in_room, edit("new")).await;
    assert!(matches!(refused, Err(SendError::MarkdownChanged)));

    let first = reply(&account, "first reply").expect("its row");
    let second = reply(&account, "second reply").expect("its row");
    change(&mut account, place_of(first), edit("new"))
        .await
        .expect("the edit is queued");
    let sent = requests(&account, "/send/m.room.message/", 1).await;
    let content = &sent[0].1;
    assert_eq!(content["m.relates_to"]["rel_type"], "m.replace");
    assert_eq!(content["m.relates_to"]["event_id"], "$first:hs.test");
    assert_eq!(content["m.new_content"]["body"], "new");
    change(&mut account, place_of(second), DELETE)
        .await
        .expect("the redaction is queued");
    let redacted = requests(&account, "/redact/", 1).await;
    assert!(redacted[0].0.contains("/redact/$second:hs.test/"));

    // A thread's edit that is refused holds back the room's messages too,
    // and no row of the room's timeline says so.
    refuse(&account, "/send/", 1).await;
    change(&mut account, place_of(first), edit("newer"))
        .await
        .expect("the edit is queued");
    let held = until_held(&mut account, What::Edit).await;
    let anywhere = no_row(&account);
    change(&mut account, anywhere, Change::GiveUp { held })
        .await
        .expect("the edit is dropped");
    goes_out(&mut account, "to the room", 3).await;
    account.stop().await;
}

/// A reaction to a thread's message goes out through the thread's timeline
/// and names that message alone; the same again takes it back. A row of the
/// room's timeline is none of the thread's, and the thread's own settings
/// say whether the account is asked about first (D614). A short code goes out
/// as its emoji, and the emoji takes it back (D513).
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_s_row_is_reacted_to() {
    let options = Options {
        room_settings: Some(in_threads("always")),
        ..slow()
    };
    let (mut account, _queue) = start_with("thread-reactions", options).await;
    let room = account.room;
    let acct = account.handle.acct();
    let (root, thread) = open_thread(&mut account).await;
    let sure = SendAs {
        confirmed_for: Some(acct),
        ..SendAs::new(acct)
    };
    let thumb = "\u{1f44d}";
    let react = |row, send_as, key: &str| {
        let (done, answer) = oneshot::channel();
        let command = Command::React {
            send_as,
            room,
            thread: Some(thread),
            row,
            target: Target { acct, room },
            key: key.to_owned(),
            confirmed: false,
            done,
        };
        (command, answer)
    };
    let (command, answer) = react(root, sure, thumb);
    account.command(command);
    let refused = account.answer(answer).await;
    assert!(matches!(refused, Err(SendError::NoSuchRow)));

    let second = reply(&account, "second reply").expect("its row");
    let (command, answer) = react(second, SendAs::new(acct), thumb);
    account.command(command);
    let refused = account.answer(answer).await;
    assert!(matches!(refused, Err(SendError::ConfirmSend)));
    assert_eq!(seen(&account, "/send/m.reaction/").await, []);
    let (command, answer) = react(second, sure, ":+1:");
    account.command(command);
    account
        .answer(answer)
        .await
        .expect("the reaction is queued");
    let sent = requests(&account, "/send/m.reaction/", 1).await;
    let relation = json!({
        "rel_type": "m.annotation",
        "event_id": "$second:hs.test",
        "key": thumb,
    });
    assert_eq!(sent[0].1, json!({ "m.relates_to": relation }));
    let own = |account: &Account| {
        let row = account.thread_rows.iter().find(|r| r.key == second);
        row.is_some_and(|r| r.reactions.iter().any(|reaction| reaction.own))
    };
    tokio::time::timeout(STEP, async {
        while !own(&account) {
            account.settle().await;
        }
    })
    .await
    .expect("the thread's row shows it");

    let (command, answer) = react(second, sure, thumb);
    account.command(command);
    account.answer(answer).await.expect("it is taken back");
    tokio::time::timeout(STEP, async {
        while own(&account) {
            account.settle().await;
        }
    })
    .await
    .expect("the row shows it no more");
    let redacted = requests(&account, "/redact/", 1).await;
    assert_eq!(redacted.len(), 1);
    account.stop().await;
}

/// B614: a thread that is opened again numbers its items anew, and what was
/// asked of a message before still reaches that message. The replies that
/// came while the thread was open are the ones whose numbers change.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_opened_again_keeps_its_rows() {
    let (mut account, queue) = start_with("thread-again", slow()).await;
    let room = account.room;
    let (_, thread) = open_thread(&mut account).await;
    let live = |id: &str, body: &str| {
        let relation = json!({ "rel_type": "m.thread", "event_id": "$text:hs.test" });
        let content = json!({ "msgtype": "m.text", "body": body, "m.relates_to": relation });
        message(id, ME, &content)
    };
    let names = ["third reply", "fourth reply", "fifth reply"];
    let ids = ["$third:hs.test", "$fourth:hs.test", "$fifth:hs.test"];
    let timeline: Vec<_> = ids.iter().zip(names).map(|(id, n)| live(id, n)).collect();
    queue.push(json!({ "pos": "3", "rooms": { ROOM: { "timeline": timeline } } }));
    tokio::time::timeout(STEP, async {
        while reply(&account, "fifth reply").is_none() {
            account.settle().await;
        }
    })
    .await
    .expect("the new replies arrive");
    let before = names.map(|name| reply(&account, name));

    account.thread_rows.clear();
    account.command(Command::Threads(ThreadCommand::Open { room, thread }));
    // Asked at once, before the rows are there again.
    let third = Place {
        room,
        thread: Some(thread),
        row: before[0].expect("its row"),
    };
    change(&mut account, third, DELETE)
        .await
        .expect("the redaction is queued");
    let redacted = requests(&account, "/redact/", 1).await;
    assert!(
        redacted[0].0.contains("/redact/$third:hs.test/"),
        "{}",
        redacted[0].0
    );
    tokio::time::timeout(STEP, async {
        while reply(&account, "fifth reply").is_none() {
            account.settle().await;
        }
    })
    .await
    .expect("the rows arrive again");
    assert_eq!(
        names[1..]
            .iter()
            .map(|n| reply(&account, n))
            .collect::<Vec<_>>(),
        before[1..]
    );
    account.stop().await;
}

/// Sends `body` as the account and waits until it is queued; a reply to
/// `reply`, if given.
async fn send(account: &mut Account, body: impl Into<DraftText>, reply: Option<RowKey>) {
    send_as_bell(account, body, reply, true).await;
}

/// The same, with a reply's bell as `notify` says.
async fn send_as_bell(
    account: &mut Account,
    body: impl Into<DraftText>,
    reply: Option<RowKey>,
    notify: bool,
) {
    let acct = account.handle.acct();
    let room = account.room;
    let send_as = SendAs::new(acct);
    let body = body.into();
    let (done, sent) = oneshot::channel();
    account.command(match reply {
        None => Command::SendText {
            send_as,
            room,
            body,
            done,
        },
        Some(row) => Command::SendReply {
            send_as,
            room,
            thread: None,
            row,
            target: Target { acct, room },
            body,
            notify,
            confirmed: false,
            done,
        },
    });
    account.answer(sent).await.expect("the message is queued");
    account.settle().await;
}

/// A mention goes out as a link with the name, and the message names each
/// person it mentions once and the room, in a new message and in a reply. An
/// edit mentions whom its text still names: someone taken out of it is not
/// mentioned any more, and someone the text never showed still is.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_says_whom_it_mentions() {
    let (mut account, _queue) = start("mentions").await;
    let others = row(&account, "another's");
    let other = account.rows.iter().find(|r| r.key == others);
    let other = other.and_then(|r| r.sender).expect("the sender's key");
    let link = format!("https://matrix.to/#/{OTHER}");
    let mention = |range, to| DraftMention { range, to };
    let to = |text: &str, mentions| DraftText {
        text: text.to_owned(),
        mentions,
        ..DraftText::default()
    };
    let both = to(
        "**hi** @Ot*her* @Ot*her* and @room",
        vec![
            mention(7..15, MentionTo::User(other)),
            mention(16..24, MentionTo::User(other)),
            mention(29..34, MentionTo::Everyone),
        ],
    );
    send(&mut account, both, None).await;
    let linked = "https://matrix.to/#/@dave:hs.test".to_owned();
    let answer = to("see @Dave", vec![mention(4..9, MentionTo::Link(linked))]);
    send(&mut account, answer, Some(others)).await;
    let sent = requests(&account, "/send/m.room.message/", 2).await;
    let (message, reply) = (&sent[0].1, &sent[1].1);
    assert_eq!(message["body"], "**hi** @Ot*her* @Ot*her* and @room");
    assert_eq!(
        message["formatted_body"],
        format!(
            "<strong>hi</strong> <a href=\"{link}\">@Ot*her*</a> \
             <a href=\"{link}\">@Ot*her*</a> and @room"
        )
    );
    assert_eq!(
        message["m.mentions"],
        json!({ "user_ids": [OTHER], "room": true })
    );
    // A reply also mentions whom it answers.
    let mut named: Vec<&str> = reply["m.mentions"]["user_ids"]
        .as_array()
        .expect("whom it mentions")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    named.sort_unstable();
    assert_eq!(named, [OTHER, "@dave:hs.test"]);

    // The message's text shows no link to OTHER, whom it mentions.
    let place = place(&account, "a text");
    let edited = to(
        "now @Erin",
        vec![mention(
            4..9,
            MentionTo::Link("https://matrix.to/#/@erin:hs.test".to_owned()),
        )],
    );
    let edited = Change::Edit {
        text: edited,
        markdown: true,
    };
    change(&mut account, place, edited)
        .await
        .expect("the edit is queued");
    let sent = requests(&account, "/send/m.room.message/", 3).await;
    let edit = &sent[2].1;
    assert_eq!(
        edit["m.new_content"]["m.mentions"]["user_ids"],
        json!([OTHER, "@erin:hs.test"])
    );
    assert_eq!(edit["m.mentions"]["user_ids"], json!(["@erin:hs.test"]));
    account.stop().await;
}

/// A reply mentions who wrote the message it answers exactly when its bell is
/// on (D695). With it off, whom its text names is mentioned all the same, and
/// an edit doesn't bring the other back. One's own message mentions nobody.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_mentions_whom_its_bell_says() {
    let (mut account, _queue) = start("reply-bell").await;
    let others = Some(row(&account, "another's"));
    let own = Some(row(&account, "a text"));
    let named = DraftText {
        text: "@Carol too".to_owned(),
        mentions: vec![DraftMention {
            range: 0..6,
            to: MentionTo::Link(format!("https://matrix.to/#/{OTHER}")),
        }],
        ..DraftText::default()
    };
    let hers = json!({ "user_ids": [OTHER] });
    let nobody = json!({});
    let path = "/send/m.room.message/";
    let replies = [
        (DraftText::from("loud"), others, true, &hers),
        (named, others, false, &hers),
        ("to myself".into(), own, true, &nobody),
        ("quiet".into(), others, false, &nobody),
    ];
    for (n, (body, answers, notify, mentions)) in replies.into_iter().enumerate() {
        send_as_bell(&mut account, body, answers, notify).await;
        let sent = &requests(&account, path, n + 1).await[n].1;
        assert_eq!(&sent["m.mentions"], mentions, "message {n}");
        assert!(sent["m.relates_to"]["m.in_reply_to"].is_object());
    }

    let quiet = place(&account, "quiet");
    change(&mut account, quiet, edit("still quiet"))
        .await
        .expect("the edit is queued");
    let edited = &requests(&account, path, 5).await[4].1;
    assert_eq!(edited["m.new_content"]["body"], "still quiet");
    assert_eq!(edited["m.new_content"]["m.mentions"], nobody);
    assert_eq!(edited["m.mentions"], nobody);
    account.stop().await;
}

/// A draft is stored with the message it answers and its bell, and comes back;
/// the row it answers is found while the room's timeline holds it.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_is_stored_and_read_again() {
    let (mut account, _queue) = start("drafts").await;
    let answered = row(&account, "another's");
    let place = DraftPlace {
        room: account.room,
        thread: None,
    };
    let load = |account: &mut Account| {
        let (done, answer) = oneshot::channel();
        account.command(Command::Drafts(DraftCommand::Load { done }));
        answer
    };
    let answer = load(&mut account);
    assert_eq!(account.answer(answer).await, Some(Vec::new()));
    let draft = Draft {
        text: "half a tho".into(),
        answers: Some(Answers::Row(answered)),
        notify: false,
    };
    let store = |account: &mut Account, draft| {
        let (done, written) = oneshot::channel();
        account.command(Command::Drafts(DraftCommand::Store { place, draft, done }));
        written
    };
    let written = store(&mut account, Some(draft));
    assert!(account.answer(written).await);
    let answer = load(&mut account);
    let stored = account.answer(answer).await.expect("the store reads");
    let [(at, back)] = stored.as_slice() else {
        panic!("one draft is stored");
    };
    assert_eq!((*at, &back.text), (place, &"half a tho".into()));
    assert!(!back.notify, "the bell stays off");
    let Some(Answers::Stored(reply)) = back.answers.clone() else {
        panic!("the draft answers a message");
    };
    for (room, found) in [
        (account.room, Some(FoundReply::Row(answered))),
        (RoomKey(u64::MAX), None),
    ] {
        let (done, answer) = oneshot::channel();
        account.command(Command::Drafts(DraftCommand::FindReply {
            place: DraftPlace { room, thread: None },
            reply: reply.clone(),
            done,
        }));
        assert_eq!(account.answer(answer).await, found);
    }
    let written = store(&mut account, None);
    assert!(account.answer(written).await);
    let answer = load(&mut account);
    assert_eq!(account.answer(answer).await, Some(Vec::new()));
    account.stop().await;
}

/// Drafts given to the account just before it is stopped are written before
/// the stop is answered: a profile that is disconnected, or an account that
/// moves, gives its last words so (D240, D242, D412).
#[tokio::test(flavor = "multi_thread")]
async fn drafts_given_before_a_stop_are_written() {
    let (account, _queue) = start("drafts-stop").await;
    let place = DraftPlace {
        room: account.room,
        thread: None,
    };
    let written = ["half a", "half a tho"].map(|text| {
        let draft = Some(Draft {
            text: text.into(),
            ..Draft::default()
        });
        let (done, written) = oneshot::channel();
        account.command(Command::Drafts(DraftCommand::Store { place, draft, done }));
        written
    });
    account.stop().await;
    let answers = written.map(|mut written| written.try_recv());
    assert_eq!(answers, [Ok(true), Ok(true)]);
}

/// A message that waits in the send queue goes out once, as it was edited,
/// and still answers the message it answered. An answer to "take it back"
/// never redacts a message that has been sent.
#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_message_is_edited_before_it_goes_out() {
    let (mut account, _queue) = start("waiting-edits").await;
    // The first message holds the queue up for as long as the test needs.
    Mock::given(path_regex("/send/"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "event_id": "$slow:hs.test" }))
                .set_delay(Duration::from_secs(4)),
        )
        .up_to_n_times(1)
        .with_priority(1)
        .mount(account.server.server())
        .await;
    let answered = row(&account, "another's");
    send(&mut account, "slow", None).await;
    send(&mut account, "waiting", Some(answered)).await;
    let waiting = place(&account, "waiting");
    change(&mut account, waiting, edit("edited"))
        .await
        .expect("the edit is taken");
    let sent = requests(&account, "/send/m.room.message/", 2).await;
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1].1["body"], "edited");
    assert_eq!(
        sent[1].1["m.relates_to"]["m.in_reply_to"]["event_id"],
        "$other:hs.test"
    );

    let take_back = Change::Delete {
        confirmed: false,
        unsent: true,
        reason: None,
    };
    let text = place(&account, "a text");
    let refused = change(&mut account, text, take_back).await;
    assert!(matches!(refused, Err(SendError::SentMeanwhile)));
    // An edit written for a composer that reads no Markdown is not sent as
    // Markdown.
    let plain = Change::Edit {
        text: "||shown||".into(),
        markdown: false,
    };
    let refused = change(&mut account, text, plain).await;
    assert!(matches!(refused, Err(SendError::MarkdownChanged)));
    account.settle().await;
    assert_eq!(seen(&account, "/redact/").await, []);
    assert_eq!(seen(&account, "/send/m.room.message/").await.len(), 2);
    account.stop().await;
}

/// A message that has not left is taken back, not redacted.
#[tokio::test(flavor = "multi_thread")]
async fn an_unsent_message_is_taken_back() {
    let (mut account, _queue) = start("unsent").await;
    account.server.server().reset().await;
    Mock::given(path_regex("/send/"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "errcode": "M_FORBIDDEN",
            "error": "no",
        })))
        .mount(account.server.server())
        .await;
    send(&mut account, "unsent", None).await;
    tokio::time::timeout(STEP, async {
        loop {
            account.settle().await;
            let failed = account
                .rows
                .iter()
                .any(|r| matches!(r.send_state, SendState::Failed(_)));
            if failed {
                return;
            }
        }
    })
    .await
    .expect("the message fails");
    let unsent = place(&account, "unsent");
    let refused = change(&mut account, unsent, edit("new")).await;
    assert!(matches!(refused, Err(SendError::NotEditable)));
    let take_back = Change::Delete {
        confirmed: false,
        unsent: true,
        reason: None,
    };
    change(&mut account, unsent, take_back)
        .await
        .expect("the message is taken back");
    account.settle().await;
    assert!(account.rows.iter().all(|r| r.key != unsent.row));
    assert_eq!(seen(&account, "/redact/").await, []);
    account.stop().await;
}

/// The room refuses the first `times` requests whose path holds `part`, for
/// good.
async fn refuse(account: &Account, part: &str, times: u64) {
    Mock::given(path_regex(part))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({
            "errcode": "M_FORBIDDEN",
            "error": "no",
        })))
        .up_to_n_times(times)
        .with_priority(1)
        .mount(account.server.server())
        .await;
}

/// Waits until `what` holds back the room's sends and gives its number.
async fn until_held(account: &mut Account, what: What) -> u64 {
    tokio::time::timeout(STEP, async {
        loop {
            if let Some(held) = account.held
                && held.what == what
            {
                return held.id;
            }
            account.settle().await;
        }
    })
    .await
    .expect("the account says what holds the room back")
}

/// Waits until nothing holds back the room's sends.
async fn until_free(account: &mut Account) {
    tokio::time::timeout(STEP, async {
        while account.held.is_some() {
            account.settle().await;
        }
    })
    .await
    .expect("nothing holds the room back");
}

/// Sends `body` and waits until the homeserver has it, as the last of
/// `count` requests.
async fn goes_out(account: &mut Account, body: &str, count: usize) {
    send(account, body, None).await;
    let sent = requests(account, "/send/", count).await;
    assert_eq!(sent.len(), count);
    assert_eq!(sent[count - 1].1["body"], body);
}

/// Presses the reaction "+" of `row`.
async fn react(account: &mut Account, row: RowKey) {
    let (done, sent) = oneshot::channel();
    let acct = account.handle.acct();
    let room = account.room;
    account.command(Command::React {
        send_as: SendAs::new(acct),
        room,
        thread: None,
        row,
        target: Target { acct, room },
        key: "+".to_owned(),
        confirmed: false,
        done,
    });
    account.answer(sent).await.expect("the reaction is queued");
}

/// What `row` says of an edit or a deletion that the homeserver refused.
fn noted(account: &Account, row: RowKey) -> Option<Done> {
    let row = account.rows.iter().find(|r| r.key == row)?;
    let unsent = row.source.as_ref()?.unsent?;
    unsent.failed.map(|_| unsent.done)
}

/// A place of the room whose row is not read.
fn no_row(account: &Account) -> Place {
    Place {
        room: account.room,
        thread: None,
        row: RowKey(0),
    }
}

/// A message the homeserver refused holds back what is written after it.
/// Sent again, both go out, in their order.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_that_failed_is_sent_again() {
    let (mut account, _queue) = start("sent-again").await;
    refuse(&account, "/send/", 1).await;
    send(&mut account, "refused", None).await;
    let held = until_held(&mut account, What::Message).await;
    send(&mut account, "after it", None).await;
    assert_eq!(seen(&account, "/send/").await.len(), 1, "it is held back");

    let anywhere = no_row(&account);
    change(&mut account, anywhere, Change::SendAgain { held })
        .await
        .expect("it is sent again");
    let sent = requests(&account, "/send/", 3).await;
    let bodies: Vec<&Value> = sent.iter().map(|(_, content)| &content["body"]).collect();
    assert_eq!(bodies, ["refused", "refused", "after it"]);
    assert_eq!(sent[0].0, sent[1].0, "under the same transaction");
    until_free(&mut account).await;

    // An answer about what went out meanwhile does nothing.
    for late in [Change::SendAgain { held }, Change::GiveUp { held }] {
        let late = change(&mut account, anywhere, late).await;
        assert!(matches!(late, Err(SendError::NothingFailed)));
    }
    assert_eq!(seen(&account, "/send/").await.len(), 3);
    assert_eq!(seen(&account, "/redact/").await, []);
    account.stop().await;
}

/// An edit, a deletion and a reaction that the homeserver refused are said,
/// and are sent again or given up, which shows the message as the
/// homeserver has it.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_that_failed_is_sent_again_or_given_up() {
    let (mut account, _queue) = start("changes-again").await;
    refuse(&account, "/send/", 1).await;
    let text = place(&account, "a text");
    change(&mut account, text, edit("edited"))
        .await
        .expect("the edit is queued");
    let held = until_held(&mut account, What::Edit).await;
    account.settle().await;
    assert_eq!(noted(&account, text.row), Some(Done::Edited));
    change(&mut account, text, Change::SendAgain { held })
        .await
        .expect("the edit is sent again");
    let sent = requests(&account, "/send/", 2).await;
    assert_eq!(sent[1].1["m.new_content"]["body"], "edited");
    until_free(&mut account).await;

    refuse(&account, "/redact/", 1).await;
    let emote = place(&account, "an emote");
    change(&mut account, emote, DELETE)
        .await
        .expect("the redaction is queued");
    let held = until_held(&mut account, What::Deletion).await;
    change(&mut account, emote, Change::GiveUp { held })
        .await
        .expect("the deletion is dropped");
    until_free(&mut account).await;
    assert_eq!(row(&account, "an emote"), emote.row, "it is back");
    goes_out(&mut account, "after", 3).await;
    assert_eq!(seen(&account, "/redact/").await.len(), 1);

    // No row says that a reaction was refused.
    refuse(&account, "/send/", 1).await;
    react(&mut account, text.row).await;
    let held = until_held(&mut account, What::Reaction).await;
    change(&mut account, text, Change::GiveUp { held })
        .await
        .expect("the reaction is dropped");
    goes_out(&mut account, "and after", 5).await;
    account.stop().await;
}

/// Whichever way a file is named, it is sent under the name its dialog
/// showed: a random one too, which is drawn when the file is prepared and
/// anew for each file (D583).
#[tokio::test(flavor = "multi_thread")]
async fn a_file_is_sent_under_the_name_that_was_shown() {
    let (mut account, _queue) = start("names").await;
    let server = &account.server;
    let limits = server
        .mock_authenticated_media_config()
        .ignore_access_token();
    limits.ok_default().mount().await;
    // An address of its own for each upload, as every homeserver gives.
    let uploads = AtomicUsize::new(0);
    Mock::given(path_regex("/upload"))
        .respond_with(move |_: &Request| {
            let number = uploads.fetch_add(1, Ordering::SeqCst);
            ResponseTemplate::new(200)
                .set_body_json(json!({ "content_uri": format!("mxc://hs.test/{number}") }))
        })
        .mount(account.server.server())
        .await;
    account.command(Command::RefreshServerFacts {
        policy: kyubi_core::egress::NetworkPolicy::Direct,
        capabilities: Vec::new(),
    });
    let room = account.room;
    let mut shown = Vec::new();
    for name in [
        NameMode::Neutral,
        NameMode::Random,
        NameMode::Random,
        NameMode::Hash,
        NameMode::Original,
    ] {
        let (done, review) = oneshot::channel();
        account.command(Command::PrepareAttachment {
            room,
            thread: None,
            attachment: Attachment {
                bytes: b"a note".to_vec(),
                name: "note.txt".to_owned(),
            },
            original_quality: None,
            done,
        });
        let review = account.answer(review).await.expect("it is prepared");
        shown.push(review.sent_name(name).expect("a name"));
        let (done, queued) = oneshot::channel();
        account.command(Command::SendAttachment {
            send_as: SendAs::new(account.handle.acct()),
            room,
            target: Target {
                acct: account.handle.acct(),
                room,
            },
            thread: None,
            answers: None,
            notify: true,
            send: AttachmentSend {
                item: review.item,
                caption: None,
                name,
                confirmed: review.findings.iter().map(|f| f.id).collect(),
            },
            confirmed: false,
            done,
        });
        account.answer(queued).await.expect("it is queued");
    }
    let sent: Vec<String> = requests(&account, "/send/", shown.len())
        .await
        .iter()
        .filter_map(|(_, body)| body["body"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(sent, shown);
    assert_eq!(
        (shown[0].as_str(), shown[4].as_str()),
        ("file.txt", "note.txt")
    );
    assert_ne!(shown[1], shown[2], "drawn anew");
    // The first digits of the SHA-256 of "a note".
    assert_eq!(shown[3], "f63e34a034f19a24.txt");
    account.stop().await;
}

/// Deleting a message whose edit the homeserver refused drops the edit: it
/// would hold the deletion back for good, with the message shown as
/// deleted.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_edit_does_not_keep_its_message() {
    let (mut account, _queue) = start("refused-edit").await;
    refuse(&account, "/send/", 1).await;
    let text = place(&account, "a text");
    for body in ["edited", "edited again"] {
        change(&mut account, text, edit(body))
            .await
            .expect("the edit is queued");
    }
    until_held(&mut account, What::Edit).await;
    change(&mut account, text, DELETE)
        .await
        .expect("the redaction is queued");
    let redacted = requests(&account, "/redact/", 1).await;
    let to = &redacted[0].0;
    assert!(to.contains("/redact/$text:hs.test/"), "{to}");
    until_free(&mut account).await;
    goes_out(&mut account, "after", 2).await;
    account.stop().await;
}

/// A failure on the way switches the room's queue off. Each way out
/// switches it on again, so that what is written after goes out.
#[tokio::test(flavor = "multi_thread")]
async fn each_way_out_switches_the_queue_on_again() {
    let (mut account, _queue) = start("switched-off").await;
    let text = place(&account, "a text");
    // A switch and not wiremock's scoped mocks: 0.6.5 sorts its mocks by
    // their priority, and a guard then ends another one than its own.
    let down = Arc::new(AtomicBool::new(true));
    let is_down = Arc::clone(&down);
    Mock::given(path_regex("/send/"))
        .and(move |_: &Request| is_down.load(Ordering::SeqCst))
        .respond_with(ResponseTemplate::new(503))
        .with_priority(1)
        .mount(account.server.server())
        .await;
    change(&mut account, text, edit("edited"))
        .await
        .expect("the edit is queued");
    let held = until_held(&mut account, What::Edit).await;
    down.store(false, Ordering::SeqCst);
    let before = seen(&account, "/send/").await.len();
    change(&mut account, text, Change::SendAgain { held })
        .await
        .expect("the edit is sent again");
    until_free(&mut account).await;
    goes_out(&mut account, "after it", before + 2).await;

    down.store(true, Ordering::SeqCst);
    change(&mut account, text, edit("once more"))
        .await
        .expect("the edit is queued");
    let held = until_held(&mut account, What::Edit).await;
    let before = seen(&account, "/send/").await.len();
    change(&mut account, text, Change::GiveUp { held })
        .await
        .expect("the edit is dropped");
    until_free(&mut account).await;
    down.store(false, Ordering::SeqCst);
    goes_out(&mut account, "after an edit", before + 1).await;

    down.store(true, Ordering::SeqCst);
    send(&mut account, "taken back", None).await;
    until_held(&mut account, What::Message).await;
    let before = seen(&account, "/send/").await.len();
    let unsent = place(&account, "taken back");
    let take_back = Change::Delete {
        confirmed: false,
        unsent: true,
        reason: None,
    };
    change(&mut account, unsent, take_back)
        .await
        .expect("the message is taken back");
    until_free(&mut account).await;
    down.store(false, Ordering::SeqCst);
    goes_out(&mut account, "after a message", before + 1).await;

    // Deleting a message drops its edit, which switched the queue off.
    down.store(true, Ordering::SeqCst);
    change(&mut account, text, edit("never sent"))
        .await
        .expect("the edit is queued");
    until_held(&mut account, What::Edit).await;
    let before = seen(&account, "/send/").await.len();
    change(&mut account, text, DELETE)
        .await
        .expect("the redaction is queued");
    requests(&account, "/redact/", 1).await;
    until_free(&mut account).await;
    down.store(false, Ordering::SeqCst);
    goes_out(&mut account, "after a deletion", before + 1).await;

    // So does pressing a reaction again that failed.
    down.store(true, Ordering::SeqCst);
    let emote = row(&account, "an emote");
    react(&mut account, emote).await;
    until_held(&mut account, What::Reaction).await;
    let before = seen(&account, "/send/").await.len();
    react(&mut account, emote).await;
    until_free(&mut account).await;
    down.store(false, Ordering::SeqCst);
    goes_out(&mut account, "after a reaction", before + 1).await;
    account.stop().await;
}

/// Taking back a message that waits behind another that failed does not
/// send that other one again: nobody asked for it.
#[tokio::test(flavor = "multi_thread")]
async fn taking_back_what_waits_sends_nothing() {
    let (mut account, _queue) = start("waits").await;
    Mock::given(path_regex("/send/"))
        .respond_with(ResponseTemplate::new(503))
        .with_priority(1)
        .mount(account.server.server())
        .await;
    send(&mut account, "failed", None).await;
    let held = until_held(&mut account, What::Message).await;
    send(&mut account, "waits", None).await;
    let before = seen(&account, "/send/").await.len();
    let waits = place(&account, "waits");
    let take_back = Change::Delete {
        confirmed: false,
        unsent: true,
        reason: None,
    };
    change(&mut account, waits, take_back)
        .await
        .expect("the message is taken back");
    // Long enough for a request of a queue that is on.
    tokio::time::sleep(Duration::from_millis(500)).await;
    account.settle().await;
    assert_eq!(seen(&account, "/send/").await.len(), before);
    assert_eq!(account.held.map(|h| h.id), Some(held));
    account.stop().await;
}

/// Queues a small file with a caption.
async fn attach(account: &mut Account) {
    // Which steps a file needs depends on the network policy.
    account.command(Command::RefreshServerFacts {
        policy: kyubi_core::egress::NetworkPolicy::Direct,
        capabilities: Vec::new(),
    });
    let room = account.room;
    let (done, review) = oneshot::channel();
    account.command(Command::PrepareAttachment {
        room,
        thread: None,
        attachment: Attachment {
            bytes: b"a note".to_vec(),
            name: "note.txt".to_owned(),
        },
        original_quality: None,
        done,
    });
    let review = account.answer(review).await.expect("it is prepared");
    let (done, queued) = oneshot::channel();
    let confirmed = review.findings.iter().map(|f| f.id).collect();
    account.command(Command::SendAttachment {
        send_as: SendAs::new(account.handle.acct()),
        room,
        target: Target {
            acct: account.handle.acct(),
            room,
        },
        thread: None,
        answers: None,
        send: AttachmentSend {
            item: review.item,
            caption: Some("a file".to_owned()),
            name: NameMode::Neutral,
            confirmed,
        },
        notify: true,
        confirmed: false,
        done,
    });
    account.answer(queued).await.expect("it is queued");
}

/// A file whose upload fails on the way holds back the text written after
/// it, and the SDK lists the file last. It is the file that is named and
/// given up, never the text.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_failed_is_not_taken_for_the_text_after_it() {
    let (mut account, _queue) = start("file").await;
    Mock::given(path_regex("/upload"))
        .respond_with(ResponseTemplate::new(503).set_delay(Duration::from_millis(300)))
        .mount(account.server.server())
        .await;
    attach(&mut account).await;
    send(&mut account, "after it", None).await;

    let held = until_held(&mut account, What::Message).await;
    let anywhere = no_row(&account);
    change(&mut account, anywhere, Change::GiveUp { held })
        .await
        .expect("the file is dropped");
    until_free(&mut account).await;
    let sent = requests(&account, "/send/", 1).await;
    assert_eq!(sent[0].1["body"], "after it");
    account.stop().await;
}

/// An animation that is reviewed plays from the item the account holds, as it
/// would be sent (D750), and no longer once the item is given up.
#[tokio::test(flavor = "multi_thread")]
async fn a_reviewed_animation_plays_until_it_is_given_up() {
    let options = Options {
        decoder: kyubi_decoder::Decoder::in_process(),
        ..slow()
    };
    let (mut account, _queue) = start_with("animation", options).await;
    let mut file = Vec::new();
    {
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut file);
        for shade in [40, 200] {
            let pixels = image::RgbaImage::from_pixel(8, 8, image::Rgba([shade, 0, 0, 255]));
            encoder
                .encode_frame(image::Frame::new(pixels))
                .expect("a frame encodes");
        }
    }
    // Which steps a file needs depends on the network policy.
    account.command(Command::RefreshServerFacts {
        policy: kyubi_core::egress::NetworkPolicy::Direct,
        capabilities: Vec::new(),
    });
    let room = account.room;
    let (done, review) = oneshot::channel();
    account.command(Command::PrepareAttachment {
        room,
        thread: None,
        attachment: Attachment {
            bytes: file,
            name: "fox.gif".to_owned(),
        },
        original_quality: None,
        done,
    });
    let item = account.answer(review).await.expect("it is prepared").item;
    let (done, played) = oneshot::channel();
    account.command(Command::PlayAttachment { item, done });
    let answer = account.answer(played).await;
    assert!(matches!(answer, PlayAnswer::Playing(_)), "{answer:?}");
    account.command(Command::DiscardAttachment { item });
    let (done, played) = oneshot::channel();
    account.command(Command::PlayAttachment { item, done });
    let answer = account.answer(played).await;
    assert!(matches!(answer, PlayAnswer::Failed), "{answer:?}");
    account.stop().await;
}

/// Puts a message that waits into the store of `client`, as an earlier run
/// leaves it.
async fn leave(client: &Client, body: &str) -> OwnedTransactionId {
    let txn = TransactionId::new();
    let content =
        AnyMessageLikeEventContent::RoomMessage(RoomMessageEventContent::text_plain(body));
    client
        .state_store()
        .save_send_queue_request(
            room_id!("!history:hs.test"),
            txn.clone(),
            MilliSecondsSinceUnixEpoch::now(),
            QueuedRequestKind::Event {
                content: SerializableEventContent::new(&content).expect("it serializes"),
                extra_content: None,
            },
            0,
        )
        .await
        .expect("the store takes it");
    txn
}

/// What failed on the way is said, and goes again by itself after a delay,
/// with what was written after it (D320).
#[tokio::test(flavor = "multi_thread")]
async fn what_failed_on_the_way_is_said_until_it_went_by_itself() {
    let options = Options {
        restart_bounds: Some(RestartBounds {
            first_ms: 1_000,
            cap_ms: 1_000,
            wake_ms: 1_000,
        }),
        ..Options::default()
    };
    let (mut account, _queue) = start_with("by-itself", options).await;
    Mock::given(path_regex("/send/"))
        .respond_with(ResponseTemplate::new(503))
        .up_to_n_times(4)
        .with_priority(1)
        .mount(account.server.server())
        .await;
    send(&mut account, "failed", None).await;
    until_held(&mut account, What::Message).await;
    assert!(account.held.is_some_and(|held| held.retried));
    send(&mut account, "after it", None).await;
    until_free(&mut account).await;
    let sent = requests(&account, "/send/", 6).await;
    let bodies: Vec<_> = sent.iter().map(|(_, content)| &content["body"]).collect();
    assert_eq!(bodies[3..], ["failed", "failed", "after it"]);
    account.stop().await;
}

/// Has the homeserver answer redactions with a fault of its own while what is
/// returned holds true.
async fn faulty_redactions(account: &Account) -> Arc<AtomicBool> {
    let down = Arc::new(AtomicBool::new(true));
    let answers = Arc::clone(&down);
    Mock::given(path_regex("/redact/"))
        .respond_with(move |_: &Request| {
            if answers.load(Ordering::SeqCst) {
                ResponseTemplate::new(503)
            } else {
                ResponseTemplate::new(200)
                    .set_body_json(json!({ "event_id": "$redaction:hs.test" }))
            }
        })
        .with_priority(1)
        .mount(account.server.server())
        .await;
    down
}

/// B208: a deletion that the homeserver answers with a fault has not failed
/// and holds back what is written after it, which is said within half a
/// minute. It can be neither sent again nor given up. Once it is through, so
/// is what waited.
#[tokio::test(flavor = "multi_thread")]
async fn a_deletion_that_takes_long_is_said() {
    let (mut account, _queue) = start("slow-deletion").await;
    let down = faulty_redactions(&account).await;
    let text = place(&account, "a text");
    let begun = tokio::time::Instant::now();
    change(&mut account, text, DELETE)
        .await
        .expect("the redaction is queued");
    send(&mut account, "after it", None).await;
    let held = until_held(&mut account, What::Deletion).await;
    let waited = begun.elapsed();
    assert!(waited > Duration::from_secs(14), "{waited:?}");
    assert!(waited < Duration::from_secs(30), "{waited:?}");
    assert!(account.held.is_some_and(|held| held.why.is_none()));
    let anywhere = no_row(&account);
    for way in [Change::SendAgain { held }, Change::GiveUp { held }] {
        let refused = change(&mut account, anywhere, way).await;
        assert!(matches!(refused, Err(SendError::NothingFailed)));
    }
    assert_eq!(seen(&account, "/send/").await, []);

    down.store(false, Ordering::SeqCst);
    let sent = requests(&account, "/send/", 1).await;
    assert_eq!(sent[0].1["body"], "after it");
    until_free(&mut account).await;
    account.stop().await;
}

/// D794: a text that waits for a file's upload is not called slow, however
/// long the upload takes, nor when it goes out itself.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_upload_is_not_said() {
    let (mut account, _queue) = start("slow-upload").await;
    let server = &account.server;
    let limits = server.mock_authenticated_media_config().ok_default();
    limits.mount().await;
    server
        .mock_media_config()
        .ok(1_000_u32.into())
        .mount()
        .await;
    Mock::given(path_regex("/upload"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "content_uri": "mxc://hs.test/a" }))
                .set_delay(Duration::from_secs(18)),
        )
        .mount(account.server.server())
        .await;
    attach(&mut account).await;
    send(&mut account, "after it", None).await;
    let begun = tokio::time::Instant::now();
    while begun.elapsed() < Duration::from_secs(17) {
        account.settle().await;
        assert!(account.held.is_none(), "{:?}", account.held);
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let sent = requests(&account, "/send/", 2).await;
    assert_eq!(sent[1].1["body"], "after it");
    account.settle().await;
    assert!(account.held.is_none());
    account.stop().await;
}

/// D794: the SDK redacts a message that was taken back on its way with the
/// room's queue locked. The account does not wait with it: what would send is
/// refused with the reason, the bar says that something is on its way, and
/// the room opens again once the queue is free.
#[tokio::test(flavor = "multi_thread")]
async fn the_account_does_not_wait_for_a_locked_queue() {
    let (mut account, _queue) = start("locked-queue").await;
    let down = faulty_redactions(&account).await;
    Mock::given(path_regex("/send/"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "event_id": "$sent:hs.test" }))
                .set_delay(Duration::from_secs(6)),
        )
        .up_to_n_times(1)
        .with_priority(1)
        .mount(account.server.server())
        .await;
    send(&mut account, "taken back", None).await;
    requests(&account, "/send/", 1).await;
    account.settle().await;
    let unsent = place(&account, "taken back");
    let take_back = Change::Delete {
        confirmed: false,
        unsent: true,
        reason: None,
    };
    change(&mut account, unsent, take_back)
        .await
        .expect("the message is taken back");
    requests(&account, "/redact/", 1).await;

    let begun = tokio::time::Instant::now();
    let text = place(&account, "a text");
    let refused = change(&mut account, text, DELETE).await;
    assert!(matches!(refused, Err(SendError::Busy)), "{refused:?}");
    let room = account.room;
    account.command(Command::CloseTimeline { room });
    account.command(Command::OpenTimeline {
        room,
        claims: TimelineClaims::none(),
    });
    // The account's turn comes before the room can be opened.
    account.command(Command::FetchTimelines);
    // Another command is served, though the room cannot be opened yet.
    let (done, answer) = oneshot::channel();
    account.command(Command::Drafts(DraftCommand::Load { done }));
    account.answer(answer).await.expect("the actor serves");
    assert!(begun.elapsed() < Duration::from_secs(12));
    until_held(&mut account, What::Unknown).await;
    assert!(account.held.is_some_and(|held| held.why.is_none()));
    let subscribed = async |account: &Account| {
        let requests = account.sync_requests().await;
        let to = |r: &Value| r["room_subscriptions"].get(ROOM).is_some();
        requests.iter().filter(|r| to(r)).count()
    };
    let before = subscribed(&account).await;
    let members = account.asked("/members").await;

    down.store(false, Ordering::SeqCst);
    until_free(&mut account).await;
    account.settle().await;
    let after = subscribed(&account).await;
    assert!(after > before, "the room opened late is asked about");
    tokio::time::timeout(STEP, async {
        while account.asked("/members").await == members {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("its members are asked for");
    let text = place(&account, "a text");
    change(&mut account, text, DELETE)
        .await
        .expect("the room is open and its queue takes it");
    account.stop().await;
}

/// What the homeserver refused in an earlier run is said as soon as its room
/// is open.
#[tokio::test(flavor = "multi_thread")]
async fn what_an_earlier_run_left_refused_is_said_in_its_room() {
    let (mut account, _queue) = start_over("earlier-refused", slow(), async |client| {
        let refused = leave(client, "refused").await;
        client
            .state_store()
            .update_send_queue_request_status(
                room_id!("!history:hs.test"),
                &refused,
                Some(QueueWedgeError::GenericApiError {
                    msg: "no".to_owned(),
                }),
            )
            .await
            .expect("the store takes it");
        leave(client, "after it").await;
    })
    .await;
    account.open(TimelineClaims::none()).await;
    let held = until_held(&mut account, What::Message).await;
    assert!(account.held.is_some_and(|held| !held.retried));
    assert_eq!(seen(&account, "/send/").await, []);
    let anywhere = no_row(&account);
    change(&mut account, anywhere, Change::GiveUp { held })
        .await
        .expect("it is dropped");
    let sent = requests(&account, "/send/", 1).await;
    assert_eq!(sent[0].1["body"], "after it");
    until_free(&mut account).await;
    account.stop().await;
}

/// A queue that was switched off without a word of what failed is said at
/// the next message. It can be sent again and not given up.
#[tokio::test(flavor = "multi_thread")]
async fn a_queue_that_is_off_for_no_known_reason_is_said() {
    let (mut account, _queue) = start("unknown").await;
    let room = account
        .client
        .get_room(room_id!("!history:hs.test"))
        .expect("the room");
    room.send_queue().set_enabled(false);
    send(&mut account, "waiting", None).await;
    let held = until_held(&mut account, What::Unknown).await;
    let anywhere = no_row(&account);
    let given_up = change(&mut account, anywhere, Change::GiveUp { held }).await;
    assert!(matches!(given_up, Err(SendError::NothingFailed)));
    assert_eq!(seen(&account, "/send/").await, []);
    change(&mut account, anywhere, Change::SendAgain { held })
        .await
        .expect("the queue goes on");
    let sent = requests(&account, "/send/", 1).await;
    assert_eq!(sent[0].1["body"], "waiting");
    until_free(&mut account).await;
    account.stop().await;
}

/// D594, D320: an account that is asked what waits to be sent says it and
/// sends nothing for that, also not what an earlier run left in a room while
/// the room list is not complete. What was refused for good waits for the
/// user, and what stands behind it too.
#[tokio::test(flavor = "multi_thread")]
async fn asking_what_waits_sends_nothing() {
    for refuse in [false, true] {
        // So many rooms that the list is not complete before the end.
        let mut first = first();
        first["lists"]["all_rooms"]["count"] = json!(1_000_000);
        let name = if refuse { "count-refused" } else { "count" };
        let (account, _queue) = start_from(name, first, slow(), async |client| {
            let one = leave(client, "one").await;
            leave(client, "two").await;
            if refuse {
                let why = QueueWedgeError::GenericApiError {
                    msg: "no".to_owned(),
                };
                client
                    .state_store()
                    .update_send_queue_request_status(room_id!("!history:hs.test"), &one, Some(why))
                    .await
                    .expect("the store takes it");
            }
        })
        .await;
        // The room is known, so that the SDK could make its queue.
        let known = async {
            while account
                .client
                .get_room(room_id!("!history:hs.test"))
                .is_none()
            {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(STEP, known).await.expect("the room");
        for _ in 0..2 {
            let (done, counted) = oneshot::channel();
            account
                .handle
                .command(Command::CountWaiting { done })
                .expect("the account runs");
            let waiting = tokio::time::timeout(STEP, counted).await;
            let waiting = waiting.expect("in time").expect("an answer");
            assert_eq!(waiting, if refuse { 0 } else { 2 });
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        assert_eq!(seen(&account, "/send/").await, []);
        account.stop().await;
    }
}
