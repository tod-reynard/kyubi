// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the message a reply answers, where its timeline has not
//! loaded it (D690 to D692), through a started actor and against
//! matrix-sdk's `MatrixMockServer`: what the device keeps is shown and asks
//! nobody, the homeserver is asked once and only when its turn comes, and
//! each answer, a deletion, an edit, a key that comes later and an ignored
//! sender show as they should. What a link names is read the same way
//! (D713). Every identifier is synthetic.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kyubi_core::layout::AcctRef;
use kyubi_core::replied::Stage;
use kyubi_core::send::{FocusFacts, PanelContext, ReceiptKind, receipt_permit};
use kyubi_matrix::account::BackupDownload;
use kyubi_matrix::account::actor::{
    AccountHandle as _, Command, Options, SendError, StickerSend, send_reply,
};
use kyubi_matrix::account::drafts::{
    Answers, Draft, DraftCommand, DraftPlace, FoundReply, StoredReply,
};
use kyubi_matrix::account::filter::TimelineClaims;
use kyubi_matrix::account::image_packs::{PackImage, Stated};
use kyubi_matrix::account::links::{LinkCame, LinkCommand, LinkLook, LinkNames};
use kyubi_matrix::account::one_line;
use kyubi_matrix::account::previews::PreviewKey;
use kyubi_matrix::account::quotes::{DraftQuote, QuoteAnswer, QuoteCommand};
use kyubi_matrix::account::receipts::ReceiptCommand;
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::{
    QuoteShown, QuoteText, ReplyPreview, RowContent, RowKey, RowThread, TimelineRow, quote_name,
};
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::account::threads::ThreadCommand;
use kyubi_matrix::key_pool::KeyPool;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedRoomId, RoomId, UserId};
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, Respond, ResponseTemplate};
use matrix_sdk::{Client, RoomState};
use matrix_sdk_base::crypto::EncryptionSettings;
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio::sync::oneshot::error::TryRecvError;

use crate::actor_timelines::{Account, ROOM, STEP, client_and_writer, create};
use crate::file_replies;
use crate::mark_read::receipts_sent;
use crate::message_edits::requests;

const ME: &str = "@alice:hs.test";
const CAROL: &str = "@carol:hs.test";
const DAVE: &str = "@dave:hs.test";

/// The message the replies answer, which the device does not hold.
const OLD: &str = "$old:hs.test";

/// Answers given in order: to the room list's connection of the sliding
/// sync, where null is a failure, or to requests for one event.
#[derive(Clone, Default)]
pub(crate) struct Queue(Arc<Mutex<VecDeque<Value>>>);

impl Queue {
    pub(crate) fn push(&self, answer: Value) {
        self.0.lock().expect("the queue").push_back(answer);
    }

    fn pop(&self) -> Option<Value> {
        self.0.lock().ok().and_then(|mut queue| queue.pop_front())
    }
}

impl Respond for Queue {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let room_list = serde_json::from_slice::<Value>(&request.body)
            .is_ok_and(|body| body["conn_id"] == "room-list");
        match room_list.then(|| self.pop()).flatten() {
            // One that the SDK does not try again by itself.
            Some(Value::Null) => ResponseTemplate::new(400)
                .set_body_json(json!({ "errcode": "M_UNKNOWN", "error": "no" })),
            Some(body) => ResponseTemplate::new(200).set_body_json(body),
            None => ResponseTemplate::new(200)
                .set_body_json(json!({ "pos": "2" }))
                .set_delay(Duration::from_millis(50)),
        }
    }
}

/// `GET /rooms/{room}/event/{event}`: a status and a body for each request,
/// in order; what was not foreseen is a 500.
struct Events(Queue);

impl Respond for Events {
    fn respond(&self, _request: &Request) -> ResponseTemplate {
        let next = self.0.pop().unwrap_or_else(|| json!([500, {}, 0]));
        let status = next[0].as_u64().and_then(|s| u16::try_from(s).ok());
        ResponseTemplate::new(status.unwrap_or(500))
            .set_body_json(&next[1])
            .set_delay(Duration::from_millis(next[2].as_u64().unwrap_or(0)))
    }
}

fn event(id: &str, sender: &str, time: u64, kind: &str, content: &Value) -> Value {
    json!({
        "type": kind,
        "event_id": id,
        "room_id": ROOM,
        "sender": sender,
        "origin_server_ts": time,
        "content": content,
    })
}

pub(crate) fn text(id: &str, sender: &str, body: &str) -> Value {
    let content = json!({ "msgtype": "m.text", "body": body });
    event(id, sender, 1_000, "m.room.message", &content)
}

/// A reply `id` of Dave's to `to`, which says "reply `id`".
fn reply(id: &str, to: &str) -> Value {
    let content = json!({
        "msgtype": "m.text",
        "body": format!("reply {id}"),
        "m.relates_to": { "m.in_reply_to": { "event_id": to } },
    });
    event(id, DAVE, 5_000, "m.room.message", &content)
}

/// An edit `id` of `CAROL`'s message `of`, made at `time`.
fn edit(id: &str, of: &str, time: u64, body: &str) -> Value {
    let content = json!({
        "msgtype": "m.text",
        "body": format!("* {body}"),
        "m.new_content": { "msgtype": "m.text", "body": body },
        "m.relates_to": { "rel_type": "m.replace", "event_id": of },
    });
    event(id, CAROL, time, "m.room.message", &content)
}

fn deletion(id: &str, of: &str) -> Value {
    let mut deletion = event(
        id,
        CAROL,
        9_000,
        "m.room.redaction",
        &json!({ "redacts": of }),
    );
    deletion["redacts"] = json!(of);
    deletion
}

/// A sync answer with `events` in the room, after a gap where `gap` names
/// the token before them.
pub(crate) fn sync(events: &[Value], gap: Option<&str>) -> Value {
    json!({
        "pos": "1",
        "lists": { "all_rooms": { "count": 1 } },
        "rooms": {
            ROOM: {
                "name": "Quotes",
                "initial": gap.is_some(),
                "limited": gap.is_some(),
                "prev_batch": gap,
                "required_state": if gap.is_some() { vec![create()] } else { Vec::new() },
                "timeline": events,
            }
        },
    })
}

/// The people the account ignores, as a sync brings them.
fn ignoring(people: &[&str]) -> Value {
    let people: serde_json::Map<String, Value> = people
        .iter()
        .map(|user| ((*user).to_owned(), json!({})))
        .collect();
    json!({
        "pos": "1",
        "lists": { "all_rooms": { "count": 1 } },
        "extensions": { "account_data": { "global": [
            { "type": "m.ignored_user_list", "content": { "ignored_users": people } },
        ] } },
    })
}

/// Has the homeserver of `account` answer requests for one event from
/// `events`.
async fn serve_events(account: &Account, events: &Queue) {
    Mock::given(method("GET"))
        .and(path_regex("/rooms/[^/]+/event/"))
        .respond_with(Events(events.clone()))
        .mount(account.server.server())
        .await;
}

/// A running account with the room open.
struct Run {
    account: Account,
    /// What its syncs bring next.
    syncs: Queue,
    /// What the homeserver answers for one event.
    events: Queue,
}

impl Run {
    /// Starts an account whose room's newest messages are `newest`, after a
    /// long history that is on the homeserver alone.
    async fn start(name: &str, newest: &[Value]) -> Self {
        Self::start_with(name, newest, Options::default()).await
    }

    /// The same, with an actor set up as `options` say.
    async fn start_with(name: &str, newest: &[Value], options: Options) -> Self {
        let (syncs, events) = (Queue::default(), Queue::default());
        syncs.push(sync(newest, Some("t500")));
        let mut account = Account::start_over(name, syncs.clone(), options, async |_| {}).await;
        serve_events(&account, &events).await;
        account.open(TimelineClaims::none()).await;
        let mut run = Self {
            account,
            syncs,
            events,
        };
        run.lists(newest).await;
        run
    }

    /// Has the homeserver answer the next request for an event so.
    fn answers(&self, status: u16, body: &Value) {
        self.events.push(json!([status, body, 0]));
    }

    /// The quote over reply `id`.
    fn quote(&self, id: &str) -> Arc<ReplyPreview> {
        quote_in(&self.account.rows, id)
    }

    /// How many requests for one event the homeserver has had.
    async fn asked(&self) -> usize {
        let requests = self.account.server.server().received_requests().await;
        let requests = requests.unwrap_or_default();
        let event = |r: &&Request| r.url.path().contains("/event/");
        requests.iter().filter(event).count()
    }

    /// Gives the quote over reply `id` its turn. Whether the homeserver was
    /// asked.
    async fn turn(&mut self, id: &str) -> bool {
        let quote = self.quote(id).quoted.expect("a message to ask for").number;
        self.ask(|done| QuoteCommand::Turn { quote, done }).await
    }

    /// Presses *Try again* there.
    async fn press(&mut self, id: &str) -> bool {
        let quote = self.quote(id).quoted.expect("a message to ask for").number;
        self.ask(|done| QuoteCommand::Press { quote, done }).await
    }

    /// What the account says that `href` names, a link in a message of the
    /// room that came as `came` says.
    async fn look(&mut self, href: &str, came: LinkCame) -> Option<LinkLook> {
        let (done, answer) = oneshot::channel();
        self.account.command(Command::Links(LinkCommand::Look {
            href: href.to_owned(),
            room: self.account.room,
            came,
            done,
        }));
        let look = self.account.answer(answer).await;
        self.account.settle().await;
        look
    }

    async fn ask(
        &mut self,
        command: impl FnOnce(oneshot::Sender<QuoteAnswer>) -> QuoteCommand,
    ) -> bool {
        let before = self.asked().await;
        let (done, answer) = oneshot::channel();
        self.account.command(Command::Quotes(command(done)));
        let answered = tokio::time::timeout(STEP, answer).await.expect("in time");
        self.account.settle().await;
        let asked = self.asked().await - before;
        assert_eq!(asked, usize::from(answered.is_ok()), "one request at most");
        answered.is_ok()
    }

    /// Lets a sync bring `events`.
    async fn sync(&mut self, events: &[Value]) {
        self.syncs.push(sync(events, None));
        self.lists(events).await;
    }

    /// Waits until the room lists what the messages among `events` say.
    async fn lists(&mut self, events: &[Value]) {
        let said: Vec<&str> = events
            .iter()
            .filter(|event| event["content"]["m.new_content"].is_null())
            .filter_map(|event| event["content"]["body"].as_str())
            .collect();
        self.account
            .until(|a| said.iter().all(|body| lists(&a.rows, body)))
            .await;
        self.account.settle().await;
    }

    /// Lets a sync bring that the account ignores `people`, on which the SDK
    /// drops the room's messages, and opens the room again.
    async fn ignore(&mut self, people: &[&str]) {
        self.syncs.push(ignoring(people));
        self.account
            .until(|a| {
                let mut said = a.rows.iter().filter_map(body);
                !said.any(|body| body.starts_with("reply "))
            })
            .await;
        self.account.settle().await;
        self.account.open(TimelineClaims::none()).await;
    }

    /// Waits until the message reply `id` answers may be asked for at its
    /// next turn.
    async fn waits_for_a_turn(&mut self, id: &str) {
        tokio::time::timeout(STEP, async {
            while self.quote(id).quoted.expect("not loaded").stage != Stage::NotAsked {
                self.account.settle().await;
            }
        })
        .await
        .expect("it may be asked for again");
    }

    /// The quote over reply `id`, once it shows the message.
    async fn found(&mut self, id: &str) -> Arc<ReplyPreview> {
        let found = |a: &Account| matches!(quote_in(&a.rows, id).shown, QuoteShown::Own);
        self.account.until(found).await;
        self.quote(id)
    }

    /// Waits until the quote over reply `id` shows this, and fails if it
    /// never does.
    async fn shows(&mut self, id: &str, shown: QuoteShown, said: Option<&str>) {
        let met = async {
            while !fits(&self.quote(id), shown, said) {
                self.account.settle().await;
            }
        };
        let _in_time = tokio::time::timeout(STEP, met).await;
        shows(&self.quote(id), shown, said);
    }

    /// Waits until the quote over reply `id` is as `fits` says.
    async fn until(&mut self, id: &str, fits: impl Fn(&ReplyPreview) -> bool) {
        let met = async {
            while !fits(&self.quote(id)) {
                self.account.settle().await;
            }
        };
        tokio::time::timeout(STEP, met).await.expect("in time");
    }

    async fn stop(self) {
        self.account.stop().await;
    }
}

/// What a row's message says.
fn body(row: &TimelineRow) -> Option<&str> {
    match &row.content {
        RowContent::Message { body, .. } => Some(body),
        _ => None,
    }
}

/// Whether a message that says `said` is among `rows`.
fn lists<'r>(rows: impl IntoIterator<Item = &'r TimelineRow>, said: &str) -> bool {
    rows.into_iter().any(|row| body(row) == Some(said))
}

fn row_of<'r>(rows: impl IntoIterator<Item = &'r TimelineRow>, said: &str) -> &'r TimelineRow {
    rows.into_iter()
        .find(|row| body(row) == Some(said))
        .expect("the row is listed")
}

fn quote_in<'r>(rows: impl IntoIterator<Item = &'r TimelineRow>, id: &str) -> Arc<ReplyPreview> {
    let row = row_of(rows, &format!("reply {id}"));
    row.reply.clone().expect("it is a reply")
}

/// Whether a quote shows this.
fn fits(quote: &ReplyPreview, shown: QuoteShown, said: Option<&str>) -> bool {
    let text = match &quote.text {
        Some(QuoteText::Said(text)) => Some(text.as_str()),
        _ => None,
    };
    quote_name(quote.shown) == quote_name(shown) && text == said
}

/// Asserts what a quote shows, and that it names a sender where it may and
/// nowhere else.
#[track_caller]
fn shows(quote: &ReplyPreview, shown: QuoteShown, said: Option<&str>) {
    assert_eq!(quote_name(quote.shown), quote_name(shown));
    let text = match &quote.text {
        Some(QuoteText::Said(text)) => Some(text.as_str()),
        Some(_) => Some("?"),
        None => None,
    };
    assert_eq!(text, said);
    let named = matches!(
        shown,
        QuoteShown::Own | QuoteShown::Pooled | QuoteShown::Undecryptable
    );
    let sender = if named { CAROL } else { "" };
    assert_eq!(quote.sender_name, sender);
    assert_eq!(quote.sender.is_some(), named);
}

/// `user`'s membership, with their display name.
fn member(id: &str, user: &str, name: &str) -> Value {
    let content = json!({ "membership": "join", "displayname": name });
    let mut member = event(id, user, 500, "m.room.member", &content);
    member["state_key"] = json!(user);
    member
}

/// B708: sliding sync leaves out most members, so the messages answered are
/// first shown under user IDs. Once the room's member list or a sync names
/// their senders, the quotes name them too: over a reply to a message that
/// is loaded, and to one that is not.
#[tokio::test(flavor = "multi_thread")]
async fn a_quote_names_its_sender_once_the_name_is_known() {
    const ANSWERED: &str = "$answered:hs.test";
    let newest = [
        text(ANSWERED, CAROL, "hello"),
        reply("$r:hs.test", ANSWERED),
        reply("$far:hs.test", OLD),
    ];
    let mut run = Run::start("quotes-names", &newest).await;
    run.answers(200, &text(OLD, CAROL, "long ago"));
    assert!(run.turn("$far:hs.test").await);
    for id in ["$r:hs.test", "$far:hs.test"] {
        assert_eq!(run.quote(id).sender_name, CAROL);
        assert!(run.quote(id).named_by_id);
    }
    for (event, name) in [("$one:hs.test", "Carol"), ("$two:hs.test", "Caroline")] {
        run.syncs.push(json!({
            "pos": "1",
            "lists": { "all_rooms": { "count": 1 } },
            "rooms": { ROOM: { "required_state": [member(event, CAROL, name)] } },
        }));
        run.account.settle().await;
        for id in ["$r:hs.test", "$far:hs.test"] {
            let quote = run.quote(id);
            assert_eq!(quote.sender_name, name, "over {id}");
            assert!(!quote.named_by_id);
        }
    }
    run.stop().await;
}

/// A message that the device keeps from an earlier sync, before a gap, is
/// shown over the reply and asked of nobody, also in a thread.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_on_this_device_asks_nobody() {
    let mut run = Run::start("quotes-device", &[text(OLD, CAROL, "kept")]).await;
    let mut in_thread = reply("$t:hs.test", OLD);
    in_thread["content"]["m.relates_to"] = json!({
        "rel_type": "m.thread",
        "event_id": "$root:hs.test",
        "is_falling_back": false,
        "m.in_reply_to": { "event_id": OLD },
    });
    let newest = [
        text("$root:hs.test", DAVE, "root"),
        reply("$r:hs.test", OLD),
        in_thread,
    ];
    run.syncs.push(sync(&newest, Some("t400")));
    run.account
        .until(|a| {
            a.rows.iter().any(
                |r| matches!(&r.content, RowContent::Message { body, .. } if body == "reply $r:hs.test"),
            )
        })
        .await;
    run.account.settle().await;
    let gone = run
        .account
        .rows
        .iter()
        .all(|r| !matches!(&r.content, RowContent::Message { body, .. } if body == "kept"));
    assert!(gone, "the timeline has not loaded the message");
    run.shows("$r:hs.test", QuoteShown::Own, Some("kept")).await;
    assert!(!run.turn("$r:hs.test").await, "nothing is left to ask for");
    assert_eq!(run.asked().await, 0);
    run.stop().await;
}

/// The homeserver is asked when the message's turn comes and not before,
/// and once for every reply to it.
#[tokio::test(flavor = "multi_thread")]
async fn the_homeserver_is_asked_once_when_the_turn_comes() {
    let newest = [reply("$a:hs.test", OLD), reply("$b:hs.test", OLD)];
    let mut run = Run::start("quotes-once", &newest).await;
    run.shows("$a:hs.test", QuoteShown::Loading, None).await;
    assert_eq!(run.asked().await, 0, "nothing was asked before its turn");
    let pressed = run.press("$a:hs.test").await;
    assert!(pressed, "a press may ask for it too");
    run.shows("$a:hs.test", QuoteShown::Failed, None).await;

    run.answers(200, &text(OLD, CAROL, "from the homeserver"));
    assert!(
        !run.turn("$a:hs.test").await,
        "a failure waits for the user"
    );
    assert!(run.press("$b:hs.test").await);
    for id in ["$a:hs.test", "$b:hs.test"] {
        run.shows(id, QuoteShown::Own, Some("from the homeserver"))
            .await;
        assert!(!run.turn(id).await);
        assert!(!run.press(id).await);
    }
    assert_eq!(run.asked().await, 2);

    // A later reply finds it at once.
    run.sync(&[reply("$c:hs.test", OLD)]).await;
    run.shows("$c:hs.test", QuoteShown::Own, Some("from the homeserver"))
        .await;
    assert_eq!(run.asked().await, 2);
    run.stop().await;
}

/// A turn that comes while a press's request is out asks for nothing, and
/// its line hears so once that request is answered, not before.
#[tokio::test(flavor = "multi_thread")]
async fn one_request_is_out_at_a_time() {
    let newest = [
        reply("$a:hs.test", OLD),
        reply("$b:hs.test", "$next:hs.test"),
    ];
    let mut run = Run::start("quotes-one", &newest).await;
    let number = |run: &Run, id| run.quote(id).quoted.expect("not loaded").number;
    run.events
        .push(json!([200, text(OLD, CAROL, "first"), 1_000]));
    let (done, pressed) = oneshot::channel();
    let quote = number(&run, "$a:hs.test");
    run.account
        .command(Command::Quotes(QuoteCommand::Press { quote, done }));
    let (done, mut turn) = oneshot::channel();
    let quote = number(&run, "$b:hs.test");
    run.account
        .command(Command::Quotes(QuoteCommand::Turn { quote, done }));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(turn.try_recv(), Err(TryRecvError::Empty));
    tokio::time::timeout(STEP, pressed)
        .await
        .expect("in time")
        .expect("it was asked for");
    let turn = tokio::time::timeout(STEP, turn).await.expect("in time");
    assert!(turn.is_err(), "nothing was asked for it");
    assert_eq!(run.asked().await, 1);

    run.answers(200, &text("$next:hs.test", CAROL, "second"));
    assert!(run.turn("$b:hs.test").await, "its next turn asks");
    run.shows("$b:hs.test", QuoteShown::Own, Some("second"))
        .await;
    run.stop().await;
}

/// What the homeserver answers, and what the quote shows of it. A refusal
/// is final, and a failure can be tried again.
#[tokio::test(flavor = "multi_thread")]
async fn each_answer_shows_as_what_it_is() {
    let ids: Vec<String> = (0..7).map(|n| format!("$q{n}:hs.test")).collect();
    let of = |n: usize| format!("$old{n}:hs.test");
    let newest: Vec<Value> = ids
        .iter()
        .enumerate()
        .map(|(n, id)| reply(id, &of(n)))
        .collect();
    let mut run = Run::start("quotes-answers", &newest).await;
    let error = |code: &str| json!({ "errcode": code, "error": "no" });
    let mut deleted = event(&of(4), CAROL, 1, "m.room.message", &json!({}));
    deleted["unsigned"] = json!({
        "redacted_because": deletion("$gone:hs.test", &of(4)),
    });
    let secret = json!({
        "algorithm": "m.megolm.v1.aes-sha2",
        "ciphertext": "AwgAEnACgAkLmt6qF84IK++J7UDH2Za1YVchHyprqTqsg",
        "device_id": "DEV",
        "sender_key": "IlRMeOPX2e0MurIyfWEucYBRVOEEUMrOHqn/8mLqMjA",
        "session_id": "c3Nzc3Nzc3Nzc3Nzc3Nzc3Nzc3Nzc3Nzc3Nzc3Nzc3M",
    });
    let mut poll = event(
        &of(6),
        CAROL,
        1,
        "org.matrix.msc3381.poll.start",
        &json!({}),
    );
    poll["content"] = json!({
        "org.matrix.msc1767.text": "Where?",
        "org.matrix.msc3381.poll.start": {
            "kind": "org.matrix.msc3381.poll.disclosed",
            "max_selections": 1,
            "question": { "org.matrix.msc1767.text": "Where to?" },
            "answers": [{ "id": "1", "org.matrix.msc1767.text": "Here" }],
        },
    });
    let answers = [
        (404, error("M_NOT_FOUND"), QuoteShown::Refused, None),
        (403, error("M_FORBIDDEN"), QuoteShown::Refused, None),
        (502, json!({}), QuoteShown::Failed, None),
        // Another message than the one asked for.
        (
            200,
            text("$other:hs.test", CAROL, "another"),
            QuoteShown::Failed,
            None,
        ),
        (200, deleted, QuoteShown::Deleted, None),
        (
            200,
            event(&of(5), CAROL, 1, "m.room.encrypted", &secret),
            QuoteShown::Undecryptable,
            None,
        ),
        (200, poll, QuoteShown::Own, Some("Where to?")),
    ];
    for (id, (status, body, shown, said)) in ids.iter().zip(&answers) {
        run.answers(*status, body);
        assert!(run.turn(id).await);
        run.shows(id, *shown, *said).await;
        assert!(!run.turn(id).await, "a turn asks once");
    }
    let asked = run.asked().await;
    for (id, (.., shown, _)) in ids.iter().zip(&answers) {
        let failed = *shown == QuoteShown::Failed;
        assert_eq!(run.press(id).await, failed, "only a failure is tried again");
    }
    assert_eq!(run.asked().await, asked + 2);
    run.stop().await;
}

/// A deletion that a sync brings takes the text away, also while the answer
/// is on its way; and what the message said is not shown again.
#[tokio::test(flavor = "multi_thread")]
async fn a_deletion_takes_the_text_away() {
    let newest = [
        reply("$a:hs.test", OLD),
        reply("$b:hs.test", "$late:hs.test"),
    ];
    let mut run = Run::start("quotes-deleted", &newest).await;
    run.answers(200, &text(OLD, CAROL, "said"));
    assert!(run.turn("$a:hs.test").await);
    run.shows("$a:hs.test", QuoteShown::Own, Some("said")).await;
    run.sync(&[deletion("$d1:hs.test", OLD)]).await;
    run.shows("$a:hs.test", QuoteShown::Deleted, None).await;

    // The homeserver takes two seconds, and the deletion comes meanwhile.
    let late = text("$late:hs.test", CAROL, "too late");
    run.events.push(json!([200, late, 2_000]));
    let quote = run.quote("$b:hs.test").quoted.expect("not loaded").number;
    let (done, answer) = oneshot::channel();
    run.account
        .command(Command::Quotes(QuoteCommand::Turn { quote, done }));
    run.sync(&[deletion("$d2:hs.test", "$late:hs.test")]).await;
    run.shows("$b:hs.test", QuoteShown::Deleted, None).await;
    run.account.answer(answer).await;
    run.account.settle().await;
    run.shows("$b:hs.test", QuoteShown::Deleted, None).await;
    run.stop().await;
}

/// The newest valid edit is what the message says, whether the homeserver
/// sent it along or a sync brings it, and a deleted edit says nothing. An
/// edit by somebody else is none.
#[tokio::test(flavor = "multi_thread")]
async fn the_newest_edit_is_shown() {
    let mut run = Run::start("quotes-edits", &[reply("$a:hs.test", OLD)]).await;
    let mut old = text(OLD, CAROL, "first");
    old["unsigned"] = json!({ "m.relations": {
        "m.replace": edit("$e1:hs.test", OLD, 2_000, "second"),
    } });
    run.answers(200, &old);
    assert!(run.turn("$a:hs.test").await);
    run.shows("$a:hs.test", QuoteShown::Own, Some("second"))
        .await;

    let mut foreign = edit("$e2:hs.test", OLD, 4_000, "forged");
    foreign["sender"] = json!(DAVE);
    run.sync(&[foreign]).await;
    run.shows("$a:hs.test", QuoteShown::Own, Some("second"))
        .await;
    run.sync(&[edit("$e3:hs.test", OLD, 3_000, "third")]).await;
    run.shows("$a:hs.test", QuoteShown::Own, Some("third"))
        .await;
    run.sync(&[deletion("$d:hs.test", "$e3:hs.test")]).await;
    run.shows("$a:hs.test", QuoteShown::Own, Some("second"))
        .await;
    run.stop().await;
}

/// The message of an ignored person is not shown, nor who wrote it; one who
/// is ignored no more is looked for again.
#[tokio::test(flavor = "multi_thread")]
async fn an_ignored_sender_is_not_shown() {
    let mut run = Run::start("quotes-ignored", &[reply("$a:hs.test", OLD)]).await;
    run.answers(200, &text(OLD, CAROL, "said"));
    assert!(run.turn("$a:hs.test").await);
    run.shows("$a:hs.test", QuoteShown::Own, Some("said")).await;

    // What was found is dropped with the change, and found again. The SDK
    // drops the room's messages too, so another reply answers it.
    for (id, ignored, shown, said) in [
        ("$b:hs.test", vec![CAROL], QuoteShown::Ignored, None),
        ("$c:hs.test", vec![], QuoteShown::Own, Some("said")),
    ] {
        run.ignore(&ignored).await;
        run.sync(&[reply(id, OLD)]).await;
        run.waits_for_a_turn(id).await;
        run.answers(200, &text(OLD, CAROL, "said"));
        assert!(run.turn(id).await, "it is asked for again");
        run.shows(id, shown, said).await;
    }
    run.stop().await;
}

/// The replies of a thread's own timeline are filled the same way.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_shows_the_message_too() {
    let mut in_thread = reply("$t:hs.test", OLD);
    in_thread["content"]["m.relates_to"] = json!({
        "rel_type": "m.thread",
        "event_id": "$root:hs.test",
        "is_falling_back": false,
        "m.in_reply_to": { "event_id": OLD },
    });
    let newest = [text("$root:hs.test", CAROL, "root"), in_thread.clone()];
    let mut run = Run::start("quotes-thread", &newest).await;
    Mock::given(method("GET"))
        .and(path_regex("/relations/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "chunk": [in_thread] })))
        .mount(run.account.server.server())
        .await;
    let inline = row_of(&run.account.rows, "reply $t:hs.test");
    let Some(RowThread::Reply { thread, .. }) = inline.thread else {
        panic!("the reply is in a thread");
    };
    let room = run.account.room;
    run.account
        .command(Command::Threads(ThreadCommand::Open { room, thread }));
    run.account.until(|a| !a.thread_rows.is_empty()).await;
    run.account.settle().await;
    let quote = quote_in(&run.account.thread_rows, "$t:hs.test");
    shows(&quote, QuoteShown::Loading, None);
    let quote = quote.quoted.expect("not loaded").number;
    run.answers(200, &text(OLD, CAROL, "said"));
    assert!(run.ask(|done| QuoteCommand::Turn { quote, done }).await);
    run.account
        .until(|a| {
            let quote = quote_in(&a.thread_rows, "$t:hs.test");
            fits(&quote, QuoteShown::Own, Some("said"))
        })
        .await;
    let quote = quote_in(&run.account.thread_rows, "$t:hs.test");
    shows(&quote, QuoteShown::Own, Some("said"));
    run.stop().await;
}

/// Asks where the message is that the stored draft of `run`'s room answers.
async fn found(run: &mut Run) -> Option<FoundReply> {
    let (done, answer) = oneshot::channel();
    run.account
        .command(Command::Drafts(DraftCommand::Load { done }));
    let stored = run.account.answer(answer).await.expect("the store reads");
    let reply = stored.first().and_then(|(_, draft)| match &draft.answers {
        Some(Answers::Stored(reply)) => Some(reply.clone()),
        _ => None,
    });
    let reply = reply.expect("a draft that answers a message is stored");
    find(run, reply).await
}

/// Asks for it until it is found as a quote that shows this.
async fn found_as(run: &mut Run, shown: QuoteShown, said: Option<&str>) -> DraftQuote {
    tokio::time::timeout(STEP, async {
        loop {
            if let Some(FoundReply::Quote(quote)) = found(run).await
                && fits(&quote.preview, shown, said)
            {
                return quote;
            }
            run.account.settle().await;
        }
    })
    .await
    .expect("the message is found")
}

/// Asks where the message is that a stored draft answers as `reply`.
async fn find(run: &mut Run, reply: StoredReply) -> Option<FoundReply> {
    let (done, answer) = oneshot::channel();
    run.account
        .command(Command::Drafts(DraftCommand::FindReply {
            place: DraftPlace {
                room: run.account.room,
                thread: None,
            },
            reply,
            done,
        }));
    run.account.answer(answer).await
}

/// Sends "answer" as a reply to `row`, which notifies its sender.
async fn answer(run: &mut Run, row: RowKey) -> Result<(), SendError> {
    answer_as(run, row, true).await
}

/// The same, as the bell says: `notify`.
async fn answer_as(run: &mut Run, row: RowKey, notify: bool) -> Result<(), SendError> {
    let (done, answer) = send_reply();
    let acct = run.account.handle.acct();
    let room = run.account.room;
    run.account.command(Command::SendReply {
        send_as: SendAs {
            acct,
            confirmed_for: None,
        },
        room,
        thread: None,
        row,
        target: Target { acct, room },
        body: "answer".into(),
        notify,
        confirmed: false,
        done,
    });
    run.account.answer(answer).await
}

/// The homeserver takes the messages that are sent from now on.
async fn takes_messages(run: &Run) {
    run.account
        .server
        .mock_room_state_encryption()
        .ignore_access_token()
        .plain()
        .mount()
        .await;
    Mock::given(path_regex("/send/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "event_id": "$s:hs.test" })))
        .mount(run.account.server.server())
        .await;
}

/// The first message the homeserver was sent.
async fn sent(run: &Run) -> Value {
    tokio::time::timeout(STEP, async {
        loop {
            let requests = run.account.server.server().received_requests().await;
            let requests = requests.unwrap_or_default();
            if let Some(sent) = requests.iter().find(|r| r.url.path().contains("/send/")) {
                return serde_json::from_slice::<Value>(&sent.body).expect("JSON");
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("a message is sent")
}

/// A draft from an earlier run answers its message though the timeline has
/// not loaded it, and does not once that was deleted.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_answers_a_message_that_is_not_loaded() {
    let mut run = Run::start("quotes-draft", &[text(OLD, CAROL, "kept")]).await;
    takes_messages(&run).await;
    let row = row_of(&run.account.rows, "kept").key;
    let place = DraftPlace {
        room: run.account.room,
        thread: None,
    };
    let draft = Some(Draft {
        text: "half a tho".into(),
        answers: Some(Answers::Row(row)),
        ..Draft::default()
    });
    let (done, written) = oneshot::channel();
    run.account
        .command(Command::Drafts(DraftCommand::Store { place, draft, done }));
    assert!(run.account.answer(written).await);
    assert_eq!(found(&mut run).await, Some(FoundReply::Row(row)));

    // A gap takes the message off the timeline.
    run.syncs
        .push(sync(&[text("$new:hs.test", DAVE, "new")], Some("t400")));
    run.account
        .until(|a| {
            a.rows
                .iter()
                .any(|r| matches!(&r.content, RowContent::Message { body, .. } if body == "new"))
        })
        .await;
    run.account.settle().await;
    let row = found_as(&mut run, QuoteShown::Own, Some("kept")).await.row;
    answer(&mut run, row).await.expect("the reply is queued");
    let sent = sent(&run).await;
    assert_eq!(sent["m.relates_to"]["m.in_reply_to"]["event_id"], OLD);
    assert_eq!(sent["m.mentions"]["user_ids"], json!([CAROL]));

    run.sync(&[deletion("$d:hs.test", OLD)]).await;
    found_as(&mut run, QuoteShown::Deleted, None).await;
    assert!(answer(&mut run, row).await.is_err());
    assert_eq!(run.asked().await, 0);
    run.stop().await;
}

/// The answer to a message that only the homeserver has needs no second
/// request for it, and goes to the thread the message is in.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_to_a_fetched_message_asks_for_it_no_more() {
    let mut run = Run::start("quotes-fetched", &[reply("$a:hs.test", OLD)]).await;
    takes_messages(&run).await;
    let mut old = text(OLD, CAROL, "said");
    old["content"]["m.relates_to"] = json!({
        "rel_type": "m.thread",
        "event_id": "$root:hs.test",
    });
    run.answers(200, &old);
    assert!(run.turn("$a:hs.test").await);
    let stored = StoredReply::of(OLD).expect("an event ID");
    let Some(FoundReply::Quote(quote)) = find(&mut run, stored).await else {
        panic!("the timeline has not loaded the message");
    };
    shows(&quote.preview, QuoteShown::Own, Some("said"));
    assert_eq!(quote.own, Some(false));
    answer(&mut run, quote.row)
        .await
        .expect("the reply is queued");
    let sent = sent(&run).await;
    let relation = &sent["m.relates_to"];
    assert_eq!(relation["m.in_reply_to"]["event_id"], OLD);
    assert_eq!(relation["rel_type"], "m.thread");
    assert_eq!(relation["event_id"], "$root:hs.test");
    assert_eq!(sent["m.mentions"]["user_ids"], json!([CAROL]));
    assert_eq!(run.asked().await, 1);
    run.stop().await;
}

/// The bell decides whom the answer to such a message notifies too, whether
/// it is a text, a file or a sticker (D695).
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_with_the_bell_off_mentions_nobody() {
    let mut run = Run::start("quotes-silent", &[reply("$a:hs.test", OLD)]).await;
    takes_messages(&run).await;
    file_replies::takes_files(&run.account).await;
    run.answers(200, &text(OLD, CAROL, "said"));
    assert!(run.turn("$a:hs.test").await);
    let stored = StoredReply::of(OLD).expect("an event ID");
    let Some(FoundReply::Quote(quote)) = find(&mut run, stored).await else {
        panic!("the timeline has not loaded the message");
    };
    let queued = answer_as(&mut run, quote.row, false).await;
    queued.expect("the reply is queued");
    let me = SendAs::new(run.account.handle.acct());
    let file = file_replies::note(&mut run.account, None).await;
    let row = Some(quote.row);
    let queued = file_replies::send(&mut run.account, &file, None, row, me, false).await;
    queued.expect("the file is queued");
    for notify in [false, true] {
        let queued = sticker(&mut run, quote.row, notify).await;
        queued.expect("the sticker is queued");
    }
    let sent = requests(&run.account, "/send/", 4).await;
    let hers = json!({ "user_ids": [CAROL] });
    let nobody = json!({});
    for ((_, sent), mentions) in sent.iter().zip([&nobody, &nobody, &nobody, &hers]) {
        assert_eq!(sent["m.relates_to"]["m.in_reply_to"]["event_id"], OLD);
        assert_eq!(&sent["m.mentions"], mentions);
    }
    run.stop().await;
}

/// Sends a sticker as the answer to `row`, with the bell as `notify` says.
async fn sticker(run: &mut Run, row: RowKey, notify: bool) -> Result<(), SendError> {
    let (done, answer) = oneshot::channel();
    let (acct, room) = (run.account.handle.acct(), run.account.room);
    run.account.command(Command::SendSticker(StickerSend {
        send_as: SendAs::new(acct),
        room,
        target: Target { acct, room },
        thread: None,
        answers: Some(row),
        image: Box::new(PackImage {
            uri: "mxc://hs.test/wave".into(),
            picture: PreviewKey(1),
            shortcode: "wave".into(),
            description: "wave".into(),
            emoji: false,
            sticker: true,
            stated: Stated::default(),
        }),
        notify,
        confirmed: false,
        done,
    }));
    run.account.answer(answer).await
}

/// Such a message of the account's own is known to be, so that its answer has
/// no bell, and the answer mentions nobody (D695).
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_to_an_own_message_mentions_nobody() {
    let mut run = Run::start("quotes-own-answer", &[reply("$a:hs.test", OLD)]).await;
    takes_messages(&run).await;
    run.answers(200, &text(OLD, ME, "mine"));
    assert!(run.turn("$a:hs.test").await);
    let stored = StoredReply::of(OLD).expect("an event ID");
    let Some(FoundReply::Quote(quote)) = find(&mut run, stored).await else {
        panic!("the timeline has not loaded the message");
    };
    assert_eq!(quote.own, Some(true));
    let queued = answer_as(&mut run, quote.row, true).await;
    queued.expect("the reply is queued");
    assert_eq!(sent(&run).await["m.mentions"], json!({}));
    run.stop().await;
}

/// A file answers such a message as a text does, with no second request for
/// it, and one that was deleted not at all (B1060).
#[tokio::test(flavor = "multi_thread")]
async fn a_file_answers_a_message_that_is_not_loaded() {
    let mut run = Run::start("quotes-file", &[reply("$a:hs.test", OLD)]).await;
    takes_messages(&run).await;
    file_replies::takes_files(&run.account).await;
    run.answers(200, &text(OLD, CAROL, "said"));
    assert!(run.turn("$a:hs.test").await);
    let stored = StoredReply::of(OLD).expect("an event ID");
    let Some(FoundReply::Quote(quote)) = find(&mut run, stored).await else {
        panic!("the timeline has not loaded the message");
    };
    let me = SendAs::new(run.account.handle.acct());
    let row = Some(quote.row);
    let file = file_replies::note(&mut run.account, None).await;
    let queued = file_replies::send(&mut run.account, &file, None, row, me, true).await;
    queued.expect("the file is queued");
    let sent = sent(&run).await;
    assert_eq!(sent["msgtype"], "m.file");
    assert_eq!(sent["m.relates_to"]["m.in_reply_to"]["event_id"], OLD);
    assert_eq!(sent["m.mentions"]["user_ids"], json!([CAROL]));
    assert_eq!(run.asked().await, 1);

    run.sync(&[deletion("$d:hs.test", OLD)]).await;
    let file = file_replies::note(&mut run.account, None).await;
    let refused = file_replies::send(&mut run.account, &file, None, row, me, true).await;
    assert!(refused.is_err());
    run.stop().await;
}

/// A read receipt that the homeserver is slow to answer holds no turn up
/// (B706).
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_receipt_holds_no_turn_up() {
    const SLOW: Duration = Duration::from_secs(20);
    let options = Options {
        room_settings: Some(receipts_sent("private").1),
        ..Options::default()
    };
    let newest = [reply("$r:hs.test", OLD)];
    let mut run = Run::start_with("quotes-receipt", &newest, options).await;
    Mock::given(method("POST"))
        .and(path_regex("/receipt/"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({}))
                .set_delay(SLOW),
        )
        .mount(run.account.server.server())
        .await;
    let panel = PanelContext {
        account: AcctRef::new(1),
        acct: kyubi_core::key_pool::AcctId::new(run.account.handle.acct().as_u128()),
        room: run.account.room.0,
        thread: None,
    };
    let focus = FocusFacts {
        panel: Some(panel),
        composer_focused: false,
        draft_nonempty: false,
        at_tail: true,
        window_active: true,
        covered: false,
    };
    let permit = receipt_permit(focus, panel, ReceiptKind::Read).expect("a permit");
    let receipt = ReceiptCommand::Permitted(permit);
    run.account.command(Command::Receipts(receipt));
    let gone_out = async || {
        let requests = run.account.server.server().received_requests().await;
        let requests = requests.unwrap_or_default();
        requests.iter().any(|r| r.url.path().contains("/receipt/"))
    };
    tokio::time::timeout(STEP, async {
        while !gone_out().await {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the receipt goes out");

    run.answers(200, &text(OLD, CAROL, "found"));
    let asked = Instant::now();
    assert!(run.turn("$r:hs.test").await);
    assert!(asked.elapsed() < SLOW / 2, "it waited for the receipt");
    run.shows("$r:hs.test", QuoteShown::Own, Some("found"))
        .await;
    run.stop().await;
}

/// What a formatted message comes to on its line: each run's words, with
/// whether they are covered and which picture may stand for them.
fn line_of(quote: &ReplyPreview) -> Vec<(String, bool, Option<PreviewKey>)> {
    let Some(QuoteText::Line(runs)) = &quote.text else {
        return Vec::new();
    };
    let run = |run: &one_line::Run| {
        let picture = run.picture.as_ref().map(|picture| picture.preview);
        (run.text.to_string(), run.style.spoiler, picture)
    };
    runs.iter().map(run).collect()
}

/// `event` with `html` as its formatted body.
fn formatted(mut event: Value, html: &str) -> Value {
    event["content"]["format"] = json!("org.matrix.custom.html");
    event["content"]["formatted_body"] = json!(html);
    event
}

/// The words of a spoiler are covered in the quote, and no others (D696).
#[tokio::test(flavor = "multi_thread")]
async fn a_spoiler_stays_hidden() {
    let mut run = Run::start("quotes-spoiler", &[reply("$a:hs.test", OLD)]).await;
    let old = formatted(
        text(OLD, CAROL, "it was the butler"),
        "it was <span data-mx-spoiler>the butler</span>",
    );
    run.answers(200, &old);
    assert!(run.turn("$a:hs.test").await);
    let quote = run.found("$a:hs.test").await;
    let line = [
        ("it was ".to_owned(), false, None),
        ("the butler".to_owned(), true, None),
    ];
    assert_eq!(line_of(&quote), line);
    assert!(!format!("{quote:?}").contains("butler"));
    run.stop().await;
}

/// A quote has the formatted text of the message it answers, whether the
/// room's timeline has loaded it or the homeserver gave it: a custom emoji
/// with the picture the message's own row has. Where that text has nothing
/// to show it says the plain one, and where all of it is folded away
/// neither (D696).
#[tokio::test(flavor = "multi_thread")]
async fn a_quote_keeps_the_formatting() {
    let emoji = r#"<img data-mx-emoticon src="mxc://hs.test/wave" alt=":wave:">"#;
    let hello = format!("<b>hi</b> {emoji}");
    let loaded = formatted(text("$b:hs.test", CAROL, "**hi** :wave:"), &hello);
    let events = [
        loaded,
        reply("$c:hs.test", "$b:hs.test"),
        reply("$a:hs.test", OLD),
        formatted(
            text("$d:hs.test", CAROL, "secret"),
            "<details>secret</details>",
        ),
        reply("$e:hs.test", "$d:hs.test"),
        formatted(text("$f:hs.test", CAROL, "just this"), "<p> </p>"),
        reply("$g:hs.test", "$f:hs.test"),
    ];
    let mut run = Run::start("quotes-formatted", &events).await;
    run.answers(200, &formatted(text(OLD, CAROL, "**hi** :wave:"), &hello));
    assert!(run.turn("$a:hs.test").await);
    let far = line_of(run.found("$a:hs.test").await.as_ref());
    let near = line_of(run.found("$c:hs.test").await.as_ref());
    let picture = near.last().and_then(|(.., picture)| *picture);
    assert!(picture.is_some());
    let line = [
        ("hi".to_owned(), false, None),
        (" ".to_owned(), false, None),
        (":wave:".to_owned(), false, picture),
    ];
    assert_eq!(near, line);
    assert_eq!(far, line);
    let folded = run.found("$e:hs.test").await;
    assert_eq!(folded.text, Some(QuoteText::Wordless));
    // An edit has a formatted text of its own, beside one that begins with a
    // star for clients that know no edits, and a deletion leaves neither.
    let mut edited = edit("$h:hs.test", OLD, 3_000, "bye");
    let html = |body: &str| json!(format!("{body}<i>bye</i>"));
    edited["content"]["format"] = json!("org.matrix.custom.html");
    edited["content"]["formatted_body"] = html("* ");
    edited["content"]["m.new_content"]["format"] = json!("org.matrix.custom.html");
    edited["content"]["m.new_content"]["formatted_body"] = html("");
    run.sync(&[edited]).await;
    let bye = [("bye".to_owned(), false, None)];
    run.until("$a:hs.test", |quote| line_of(quote) == bye).await;
    run.sync(&[deletion("$i:hs.test", OLD)]).await;
    run.shows("$a:hs.test", QuoteShown::Deleted, None).await;
    run.shows("$g:hs.test", QuoteShown::Own, Some("just this"))
        .await;
    run.stop().await;
}

/// What a composer says of a loaded message that its draft answers is read
/// from the message's row, and is what a quote of the message says (D1251):
/// formatted or not, edited and deleted.
#[tokio::test(flavor = "multi_thread")]
async fn a_row_says_what_a_quote_of_it_says() {
    let emoji = r#"<img data-mx-emoticon src="mxc://hs.test/wave" alt=":wave:">"#;
    let said = |id: &str, body: &str, html: &str| formatted(text(id, CAROL, body), html);
    let question = json!({
        "org.matrix.msc3381.poll.start": {
            "question": { "org.matrix.msc1767.text": "Where to?" },
            "answers": [{ "id": "a", "org.matrix.msc1767.text": "Away" }],
        }
    });
    let kind = "org.matrix.msc3381.poll.start";
    let messages = [
        text("$m0:hs.test", CAROL, "one\n\ntwo"),
        said("$m1:hs.test", "hi :wave:", &format!("<b>hi</b> {emoji}")),
        said("$m2:hs.test", "a b", "a <span data-mx-spoiler>b</span>"),
        said("$m3:hs.test", "folded", "<details>folded</details>"),
        said("$m4:hs.test", "nothing", "<p> </p>"),
        event("$m5:hs.test", CAROL, 1_000, kind, &question),
    ];
    let replies =
        (0..messages.len()).map(|n| reply(&format!("$r{n}:hs.test"), &format!("$m{n}:hs.test")));
    let all: Vec<Value> = messages.iter().cloned().chain(replies).collect();
    let mut run = Run::start("quotes-of-rows", &all).await;
    let agree = |run: &Run, n: usize| {
        let messages = run
            .account
            .rows
            .iter()
            .filter(|row| row.time == Some(1_000));
        let row = messages.clone().nth(n).expect("a message");
        let quote = run.quote(&format!("$r{n}:hs.test"));
        assert_eq!(ReplyPreview::of_row(row), *quote, "message {n}");
        quote.shown
    };
    for n in 0..messages.len() {
        assert_eq!(agree(&run, n), QuoteShown::Own);
    }
    run.sync(&[edit("$e:hs.test", "$m1:hs.test", 3_000, "three\nfour")])
        .await;
    run.shows("$r1:hs.test", QuoteShown::Own, Some("three\nfour"))
        .await;
    agree(&run, 1);
    run.sync(&[deletion("$d:hs.test", "$m0:hs.test")]).await;
    run.shows("$r0:hs.test", QuoteShown::Deleted, None).await;
    run.stop().await;
}

/// The account's return online allows one more turn for what failed, and
/// one only.
#[tokio::test(flavor = "multi_thread")]
async fn a_return_online_asks_once_more() {
    let mut run = Run::start("quotes-online", &[reply("$a:hs.test", OLD)]).await;
    assert!(run.turn("$a:hs.test").await, "it answers with a failure");
    assert!(!run.turn("$a:hs.test").await);
    run.syncs.push(Value::Null);
    run.waits_for_a_turn("$a:hs.test").await;
    assert_eq!(run.asked().await, 1, "only its turn asks");
    assert!(run.turn("$a:hs.test").await);
    assert!(!run.turn("$a:hs.test").await);
    run.stop().await;
}

/// A deletion stands though the account looks for every message anew and an
/// answer from before it arrives.
#[tokio::test(flavor = "multi_thread")]
async fn a_deletion_outlives_a_change_of_ignored_people() {
    let mut run = Run::start("quotes-both", &[reply("$a:hs.test", OLD)]).await;
    run.events
        .push(json!([200, text(OLD, CAROL, "too late"), 3_000]));
    let quote = run.quote("$a:hs.test").quoted.expect("not loaded").number;
    let (done, answer) = oneshot::channel();
    run.account
        .command(Command::Quotes(QuoteCommand::Turn { quote, done }));
    run.sync(&[deletion("$d:hs.test", OLD)]).await;
    run.shows("$a:hs.test", QuoteShown::Deleted, None).await;
    run.ignore(&[DAVE]).await;
    let answered = tokio::time::timeout(STEP, answer).await.expect("in time");
    assert_eq!(answered, Ok(QuoteAnswer::Answered));
    run.sync(&[reply("$b:hs.test", OLD)]).await;
    run.shows("$b:hs.test", QuoteShown::Deleted, None).await;
    run.stop().await;
}

/// [`ME`] is the account's own user, whose messages the quotes name as any.
#[tokio::test(flavor = "multi_thread")]
async fn an_own_message_is_shown_as_any_other() {
    let mut run = Run::start("quotes-own", &[reply("$a:hs.test", OLD)]).await;
    run.answers(200, &text(OLD, ME, "mine"));
    assert!(run.turn("$a:hs.test").await);
    let quote = run.found("$a:hs.test").await;
    assert_eq!(quote.sender_name, ME);
    run.stop().await;
}

/// Another device, whose sessions the account lacks.
struct Device {
    client: Client,
    room: OwnedRoomId,
}

impl Device {
    async fn new(run: &Run, name: &str) -> Self {
        let (client, _dir, _writer) = client_and_writer(&run.account.server, name).await;
        let room = RoomId::parse(ROOM).expect("a room ID");
        Self { client, room }
    }

    /// `event` as this device sends it, in its room's session.
    async fn seals(&self, mut event: Value) -> Value {
        let machine = self.client.olm_machine_for_testing().await;
        let machine = machine.as_ref().expect("the client has its encryption");
        let nobody = std::iter::empty::<&UserId>();
        machine
            .share_room_key(&self.room, nobody, EncryptionSettings::default())
            .await
            .expect("a session is made");
        let content = Raw::new(&event["content"]).expect("it serialises");
        let sealed = machine
            .encrypt_room_event_raw(&self.room, "m.room.message", &content.cast_unchecked())
            .await
            .expect("it is encrypted");
        event["type"] = json!("m.room.encrypted");
        event["content"] = serde_json::from_str(sealed.content.json().get()).expect("JSON");
        event
    }

    /// Its next message is in a new session.
    async fn turns_over(&self) {
        let machine = self.client.olm_machine_for_testing().await;
        let machine = machine.as_ref().expect("the client has its encryption");
        machine
            .discard_room_key(&self.room)
            .await
            .expect("the session is dropped");
    }

    /// Gives the account every key it has.
    async fn shares(&self, run: &mut Run) {
        let machine = self.client.olm_machine_for_testing().await;
        let machine = machine.as_ref().expect("the client has its encryption");
        let keys = machine.store().export_room_keys(|_| true).await;
        let own = run.account.client.olm_machine_for_testing().await;
        own.as_ref()
            .expect("the client has its encryption")
            .store()
            .import_exported_room_keys(keys.expect("the keys are read"), |_, _| {})
            .await
            .expect("the keys are kept");
        drop(own);
        run.account.settle().await;
    }
}

/// A message that cannot be decrypted shows its text once the key for it
/// comes, though it is in no timeline and the homeserver is not asked again.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_that_comes_later_shows_the_text() {
    let mut run = Run::start("quotes-key", &[reply("$a:hs.test", OLD)]).await;
    let device = Device::new(&run, "quotes-key-sender").await;
    let sealed = device.seals(text(OLD, CAROL, "sealed")).await;
    run.answers(200, &sealed);
    assert!(run.turn("$a:hs.test").await);
    run.shows("$a:hs.test", QuoteShown::Undecryptable, None)
        .await;
    device.shares(&mut run).await;
    run.shows("$a:hs.test", QuoteShown::Own, Some("sealed"))
        .await;
    assert_eq!(run.asked().await, 1);
    run.stop().await;
}

/// The same for a message that was edited: with its key comes the edit's
/// text, unless the edit was deleted meanwhile; and an edit whose own key
/// comes last is shown then.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_that_comes_later_shows_the_edit() {
    const GONE: &str = "$gone:hs.test";
    let newest = [reply("$a:hs.test", OLD), reply("$b:hs.test", GONE)];
    let mut run = Run::start("quotes-key-edit", &newest).await;
    let device = Device::new(&run, "quotes-key-edit-sender").await;
    for (id, of, edited_by) in [
        ("$a:hs.test", OLD, "$e1:hs.test"),
        ("$b:hs.test", GONE, "$e2:hs.test"),
    ] {
        let mut sealed = device.seals(text(of, CAROL, "first")).await;
        let replaced = device.seals(edit(edited_by, of, 2_000, "second")).await;
        sealed["unsigned"] = json!({ "m.relations": { "m.replace": replaced } });
        run.answers(200, &sealed);
        assert!(run.turn(id).await);
        run.shows(id, QuoteShown::Undecryptable, None).await;
    }
    run.sync(&[deletion("$d:hs.test", "$e2:hs.test")]).await;
    device.shares(&mut run).await;
    run.shows("$a:hs.test", QuoteShown::Own, Some("second"))
        .await;
    run.shows("$b:hs.test", QuoteShown::Own, Some("first"))
        .await;

    device.turns_over().await;
    let third = device.seals(edit("$e3:hs.test", OLD, 3_000, "third")).await;
    run.sync(&[third]).await;
    run.shows("$a:hs.test", QuoteShown::Own, Some("second"))
        .await;
    device.shares(&mut run).await;
    run.shows("$a:hs.test", QuoteShown::Own, Some("third"))
        .await;
    run.stop().await;
}

impl Run {
    /// Starts an account whose room has one message and the state `state`.
    async fn start_in(name: &str, state: Value, options: Options) -> Self {
        Self::start_after(name, &[hello()], Some(state), options, async |_| {}).await
    }

    /// [`Self::start`], once `earlier` is done with its client.
    async fn start_after(
        name: &str,
        newest: &[Value],
        state: Option<Value>,
        options: Options,
        earlier: impl AsyncFnOnce(&Client),
    ) -> Self {
        let (syncs, events) = (Queue::default(), Queue::default());
        let mut first = sync(newest, Some("t500"));
        if let Some(state) = state {
            first["rooms"][ROOM]["required_state"] = state;
        }
        syncs.push(first);
        let mut account = Account::start_over(name, syncs.clone(), options, earlier).await;
        serve_events(&account, &events).await;
        account.open(TimelineClaims::none()).await;
        let mut run = Self {
            account,
            syncs,
            events,
        };
        run.lists(newest).await;
        run
    }
}

/// A settings route that answers `privacy.tooltips.look_up` with `value`.
fn look_up(value: &'static str) -> Options {
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let known = |key: &String| (key == "privacy.tooltips.look_up").then(|| json!(value));
            let _answered = lookup.reply.send(lookup.keys.iter().map(known).collect());
        }
    });
    Options {
        room_settings: Some(route),
        ..Options::default()
    }
}

fn hello() -> Value {
    text("$new:hs.test", DAVE, "hello")
}

/// The state of the room with Carol in it, encrypted or not.
fn with_carol(encrypted: bool) -> Value {
    let mut state = vec![
        create(),
        json!({
            "type": "m.room.member",
            "state_key": CAROL,
            "event_id": "$carol:hs.test",
            "sender": CAROL,
            "origin_server_ts": 1,
            "content": { "membership": "join", "displayname": "Carol" },
        }),
    ];
    if encrypted {
        state.push(json!({
            "type": "m.room.encryption",
            "state_key": "",
            "event_id": "$sealed:hs.test",
            "sender": CAROL,
            "origin_server_ts": 1,
            "content": { "algorithm": "m.megolm.v1.aes-sha2" },
        }));
    }
    json!(state)
}

/// A link in a message that came in the clear, in one that came encrypted,
/// and in one that only another account decrypted.
const CLEAR: LinkCame = LinkCame {
    encrypted: false,
    pooled: false,
};
const ENCRYPTED: LinkCame = LinkCame {
    encrypted: true,
    pooled: false,
};
const POOLED: LinkCame = LinkCame {
    encrypted: true,
    pooled: true,
};

fn message_link(room: &str, event: &str) -> String {
    format!("https://matrix.to/#/{room}/{event}?via=hs.test")
}

#[track_caller]
fn message(look: Option<LinkLook>) -> Arc<ReplyPreview> {
    let LinkNames::Message { preview, .. } = look.expect("the account knows it").names else {
        unreachable!("a person");
    };
    preview
}

/// D713: what a link to a message names is read from the device and asks
/// nobody. What the device lacks is asked for in a turn alone, and is there
/// at the next look.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_to_a_message_names_it() {
    let mut run = Run::start_in("link-message", with_carol(false), Options::default()).await;
    let here = message(run.look(&message_link(ROOM, "$new:hs.test"), CLEAR).await);
    assert_eq!(quote_name(here.shown), quote_name(QuoteShown::Loading));
    let here = message(run.look(&message_link(ROOM, "$new:hs.test"), CLEAR).await);
    assert_eq!(quote_name(here.shown), quote_name(QuoteShown::Own));
    assert_eq!(here.text, Some(QuoteText::Said("hello".to_owned())));

    let link = message_link(ROOM, OLD);
    let _first = run.look(&link, CLEAR).await;
    let lacking = message(run.look(&link, CLEAR).await);
    let quote = lacking.quoted.expect("a message to ask for");
    assert_eq!(quote.stage, Stage::NotAsked);
    assert_eq!(run.asked().await, 0, "a look asks nobody");
    run.answers(200, &text(OLD, CAROL, "found"));
    let quote = quote.number;
    assert!(run.ask(|done| QuoteCommand::Turn { quote, done }).await);
    let found = message(run.look(&link, CLEAR).await);
    assert_eq!(found.sender_name, "Carol");
    assert_eq!(found.text, Some(QuoteText::Said("found".to_owned())));

    // A room the account is not in, and a room alone, name nothing here.
    for href in [
        message_link("!elsewhere:hs.test", OLD),
        format!("https://matrix.to/#/{ROOM}"),
        "https://example.org/".to_owned(),
    ] {
        assert!(run.look(&href, CLEAR).await.is_none(), "{href}");
    }
    assert_eq!(run.asked().await, 1);
    run.stop().await;
}

/// D713: the sender of a message that a link names has the name that the
/// link's room knows, where the message's own room holds none for them, as a
/// room does whose members are loaded late.
#[tokio::test(flavor = "multi_thread")]
async fn a_linked_messages_sender_is_named_from_the_links_room() {
    const HALL: &str = "!hall:hs.test";
    let mut run = Run::start_in("link-sender", with_carol(false), Options::default()).await;
    let from = [
        text("$one:hs.test", CAROL, "from Carol"),
        text("$two:hs.test", DAVE, "from somebody"),
    ];
    let mut hall = sync(&from, Some("t500"));
    hall["rooms"] = json!({ HALL: hall["rooms"][ROOM] });
    run.syncs.push(hall);
    run.account.settle().await;
    for (event, name, by_id) in [
        ("$one:hs.test", "Carol", false),
        ("$two:hs.test", DAVE, true),
    ] {
        let link = message_link(HALL, event);
        let _looking = run.look(&link, CLEAR).await;
        let look = run.look(&link, CLEAR).await.expect("a message");
        // The room that gave the name, whose settings hold for the picture.
        assert_eq!(look.face_in == run.account.room, !by_id);
        let found = message(Some(look));
        assert_eq!(quote_name(found.shown), quote_name(QuoteShown::Own));
        assert_eq!((&*found.sender_name, found.named_by_id), (name, by_id));
    }
    run.stop().await;
}

/// D713: a link to a person names them as the room has them, or by their
/// user ID alone, and asks for no profile.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_to_a_person_names_them() {
    let mut run = Run::start_in("link-person", with_carol(false), Options::default()).await;
    for (user, name) in [(CAROL, Some("Carol")), ("@nobody:hs.test", None)] {
        let look = run
            .look(&format!("https://matrix.to/#/{user}"), CLEAR)
            .await;
        let LinkNames::Person(person) = look.expect("a person").names else {
            unreachable!("a message");
        };
        assert_eq!((person.user_id(), person.display_name()), (user, name));
    }
    let requests = run.account.server.server().received_requests().await;
    let requests = requests.unwrap_or_default();
    let profile = |r: &&Request| r.url.path().contains("nobody");
    assert_eq!(requests.iter().filter(profile).count(), 0);
    run.stop().await;
}

/// EG-30: the homeserver may be asked for what a link names by the setting,
/// by default not where the link's room is encrypted or its message came so,
/// and never for a link that only another account's keys decrypted.
#[tokio::test(flavor = "multi_thread")]
async fn the_setting_says_where_a_link_is_asked_for() {
    let cases = [
        ("never", false, false),
        ("unencrypted", false, true),
        ("unencrypted", true, false),
        ("always", true, true),
    ];
    let runs = cases
        .into_iter()
        .enumerate()
        .map(async |(i, (value, encrypted, asks))| {
            let name = format!("link-asks-{i}");
            let mut run = Run::start_in(&name, with_carol(encrypted), look_up(value)).await;
            let link = message_link(ROOM, OLD);
            let look = run.look(&link, CLEAR).await.expect("a message");
            assert_eq!(look.asks, asks, "{value}, encrypted: {encrypted}");
            let pooled = run.look(&link, POOLED).await.expect("a message");
            assert!(!pooled.asks, "{value}, pooled");
            let came = run.look(&link, ENCRYPTED).await.expect("a message");
            assert_eq!(came.asks, value == "always", "{value}, came encrypted");
            run.stop().await;
        });
    futures_util::future::join_all(runs).await;
    // Without an answer to read, nothing is asked.
    let mut run = Run::start_in("link-unread", with_carol(false), Options::default()).await;
    let look = run.look(&message_link(ROOM, OLD), CLEAR).await;
    assert!(!look.expect("a message").asks);
    run.stop().await;
}

/// A second room, which no timeline opens.
const OTHER: &str = "!other:hs.test";

/// A sync answer that brings it, with `events` in it.
fn other_room(events: &[Value]) -> Value {
    json!({
        "pos": "1",
        "lists": { "all_rooms": { "count": 1 } },
        "rooms": {
            OTHER: {
                "name": "Other",
                "initial": true,
                "required_state": [create()],
                "timeline": events,
            }
        },
    })
}

/// A message that the device holds and cannot decrypt is no row of the
/// account's while only a link names it. Its key, which the backup would be
/// asked for, says which message that is, so it is asked for only where the
/// link may be looked up (B727).
#[tokio::test(flavor = "multi_thread")]
async fn a_look_asks_for_no_key_where_it_may_not() {
    let options = Options {
        pool: Some(KeyPool::new()),
        backup_download: BackupDownload::OnceAndPerMessage,
        ..look_up("unencrypted")
    };
    // Before the account syncs: beside a sync this can wait forever (B729).
    let backup = async |client: &Client| {
        let made = client.encryption().backups().create().await;
        made.expect("the backup is made");
    };
    let mut run = Run::start_after(
        "link-key",
        &[hello()],
        Some(with_carol(false)),
        options,
        backup,
    )
    .await;
    let device = Device::new(&run, "link-key-sender").await;
    let sealed = device.seals(text("$sealed:hs.test", CAROL, "sealed")).await;
    run.syncs.push(other_room(&[sealed]));
    run.account.settle().await;

    let link = message_link(OTHER, "$sealed:hs.test");
    for (came, asked) in [(ENCRYPTED, 0), (CLEAR, 1)] {
        for _ in 0..2 {
            let look = run.look(&link, came).await.expect("the room is joined");
            assert_eq!(look.asks, asked == 1);
        }
        let shown = message(run.look(&link, came).await).shown;
        assert_eq!(quote_name(shown), quote_name(QuoteShown::Undecryptable));
        let requests = run.account.server.server().received_requests().await;
        let requests = requests.unwrap_or_default();
        let key = |r: &&Request| r.url.path().contains("/room_keys/keys");
        assert_eq!(requests.iter().filter(key).count(), asked);
    }
    assert_eq!(run.asked().await, 0, "the message is here");
    run.stop().await;
}

/// The answer to a look can be older than what the user did since: a room
/// the account has left is not asked about for a link's sake.
#[tokio::test(flavor = "multi_thread")]
async fn a_linked_message_of_a_room_left_since_is_not_asked_for() {
    let mut run = Run::start_in("link-left", with_carol(false), look_up("always")).await;
    let look = run.look(&message_link(ROOM, OLD), CLEAR).await;
    assert!(look.as_ref().expect("a message").asks);
    let quote = message(look).quoted.expect("a message to ask for").number;
    let mut left = sync(&[], None);
    left["rooms"][ROOM]["required_state"] = json!([{
        "type": "m.room.member",
        "state_key": ME,
        "event_id": "$left:hs.test",
        "sender": ME,
        "origin_server_ts": 2,
        "content": { "membership": "leave" },
    }]);
    run.syncs.push(left);
    let room = RoomId::parse(ROOM).expect("a room ID");
    let state = || run.account.client.get_room(&room).map(|room| room.state());
    tokio::time::timeout(STEP, async {
        while state() != Some(RoomState::Left) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the room is left");
    run.account.settle().await;
    let (done, answer) = oneshot::channel();
    run.account
        .command(Command::Quotes(QuoteCommand::Turn { quote, done }));
    let _answer = tokio::time::timeout(STEP, answer).await.expect("in time");
    assert_eq!(run.asked().await, 0);
    run.stop().await;
}
