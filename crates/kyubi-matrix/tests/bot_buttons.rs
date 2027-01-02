// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the buttons under a bot's message (D921) through a started
//! actor, on the server of `bots.rs`: what goes out for a press and where, and
//! what a press that is out of date, or whose last one is still on its way,
//! is told. How buttons are read is tested in `account/buttons.rs`. Every
//! identifier is synthetic.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eyeball_im::Vector;
use kyubi_core::bot_button::Why;
use kyubi_matrix::account::actor::{AccountHandle as _, Command, Options, SendError};
use kyubi_matrix::account::bots::{Argument, BotCommandSend, ButtonPress};
use kyubi_matrix::account::buttons::{Buttons, Does, Pressed};
use kyubi_matrix::account::read_only::READ_ONLY;
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::{RowContent, SendFailure, TimelineRow, UserKey};
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::account::threads::{ThreadCommand, ThreadKey};
use matrix_sdk::send_queue::RoomSendQueueUpdate;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, Respond, ResponseTemplate};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::actor_timelines::{Account, ROOM, STEP};
use crate::bots::{HIDDEN, INVOCATION, KNOWN, Server, sent, start_on, start_with};

const BUTTONS: &str = "com.beeper.msc4604.buttons";
const PRESS: &str = "com.beeper.msc4604.button_press";

/// The homeserver's next answers to an event that is sent; then it takes one
/// at once.
#[derive(Clone, Default)]
struct Sends(Arc<Mutex<Vec<ResponseTemplate>>>);

impl Respond for Sends {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        let mut answers = self.0.lock().expect("one test");
        let ok = ResponseTemplate::new(200).set_body_json(json!({ "event_id": "$sent:hs.test" }));
        if answers.is_empty() {
            ok
        } else {
            answers.remove(0)
        }
    }
}

/// A command button.
fn command(id: &str, name: &str, hidden: bool) -> Value {
    json!({
        "id": id,
        "label": id,
        "action": { "type": "command", "command": name, "hide_invocation": hidden },
    })
}

fn message(id: &str, body: &str, buttons: &Value) -> Value {
    json!({
        "type": "m.room.message",
        "event_id": id,
        "sender": KNOWN,
        "origin_server_ts": 2_000,
        "content": { "msgtype": "m.text", "body": body, BUTTONS: buttons },
    })
}

/// An account whose room got `events`, and its homeserver's answers to what
/// it sends.
async fn start(name: &str, events: Vec<Value>) -> (Account, Server, Sends) {
    start_in(name, events, Options::default()).await
}

/// The same with `options`.
async fn start_in(name: &str, events: Vec<Value>, options: Options) -> (Account, Server, Sends) {
    let server = Server::default();
    let mut account = start_with(name, server.clone(), options).await;
    let sends = Sends::default();
    Mock::given(method("PUT"))
        .and(path_regex("/send/"))
        .respond_with(sends.clone())
        .with_priority(1)
        .mount(account.server.server())
        .await;
    comes(&mut account, &server, events, |row| {
        Buttons::of(row, "").is_some()
    })
    .await;
    (account, server, sends)
}

/// Has the room get `events`, and waits for a message whose source `met`
/// holds of.
async fn comes(
    account: &mut Account,
    server: &Server,
    events: Vec<Value>,
    met: impl Fn(&kyubi_matrix::account::rows::RowSource) -> bool,
) {
    server.now().sync = Some(json!({ "pos": "2", "rooms": { ROOM: { "timeline": events } } }));
    account
        .until(|account| {
            let mut sources = account.rows.iter().filter_map(|row| row.source.as_deref());
            sources.any(&met)
        })
        .await;
}

/// The room's message `body`.
fn row(account: &Account, body: &str) -> TimelineRow {
    row_in(&account.rows, body)
}

fn row_in(rows: &Vector<TimelineRow>, body: &str) -> TimelineRow {
    let mut rows = rows
        .iter()
        .filter(|row| matches!(&row.content, RowContent::Message { body: of, .. } if of == body));
    rows.next().expect("the message").clone()
}

fn buttons(row: &TimelineRow) -> Buttons {
    Buttons::of(row.source.as_deref().expect("a source"), "@me:hs.test").expect("buttons")
}

/// What became of a press: the actor's answer, and what its end is told to.
type Pressing = (
    Result<(), SendError>,
    oneshot::Receiver<Option<SendFailure>>,
);

/// Presses `pressed`, a button of `row`, in the room or in `thread`.
async fn press(
    account: &mut Account,
    (row, thread): (&TimelineRow, Option<ThreadKey>),
    pressed: Pressed,
    arguments: Vec<(&str, Argument)>,
) -> Pressing {
    press_as(account, (row, thread), pressed, arguments, |_| {}).await
}

/// The same with the command changed by `other`.
async fn press_as(
    account: &mut Account,
    (row, thread): (&TimelineRow, Option<ThreadKey>),
    pressed: Pressed,
    arguments: Vec<(&str, Argument)>,
    other: impl FnOnce(&mut BotCommandSend),
) -> Pressing {
    let (answer, is_over) = pressing(account, (row, thread), pressed, arguments, other);
    (account.answer(answer).await, is_over)
}

/// Hands the press over without waiting for its answer.
fn pressing(
    account: &Account,
    (row, thread): (&TimelineRow, Option<ThreadKey>),
    pressed: Pressed,
    arguments: Vec<(&str, Argument)>,
    other: impl FnOnce(&mut BotCommandSend),
) -> (
    oneshot::Receiver<Result<(), SendError>>,
    oneshot::Receiver<Option<SendFailure>>,
) {
    let command = match &pressed.button.does {
        Does::Command(command) => Some(command.clone()),
        _ => None,
    };
    let command = command.expect("a command's button");
    let (over, is_over) = oneshot::channel();
    let (done, answer) = oneshot::channel();
    let acct = account.handle.acct();
    let mut send = BotCommandSend {
        send_as: SendAs::new(acct),
        room: account.room,
        target: Target {
            acct,
            room: account.room,
        },
        thread,
        bot: row.sender.expect("a sender"),
        name: command.name,
        parameters: command.parameters,
        arguments: arguments
            .into_iter()
            .map(|(key, value)| (key.into(), value))
            .collect(),
        body: "Clicked".to_owned(),
        hidden: command.hidden,
        confirmed: false,
        button: Some(ButtonPress {
            pressed,
            shown_in: thread,
            over,
        }),
        done,
    };
    other(&mut send);
    account.command(Command::SendToBot(send));
    (answer, is_over)
}

/// The end of a press.
async fn end(over: oneshot::Receiver<Option<SendFailure>>) -> Option<SendFailure> {
    let over = tokio::time::timeout(STEP, over).await;
    over.expect("it ends").expect("it is said")
}

fn off(answer: &Result<(), SendError>) -> Option<Why> {
    match answer {
        Err(SendError::ButtonOff(why)) => Some(*why),
        _ => None,
    }
}

/// A press goes out as the command, says of which button it is, and mentions
/// the bot alone; one without a message goes out as no message.
#[tokio::test(flavor = "multi_thread")]
async fn a_press_goes_out_as_the_command_of_its_button() {
    let mut values = command("ban", "ban", false);
    values["action"]["parameters"] = json!([
        { "key": "days", "schema": { "schema_type": "primitive", "type": "integer" } },
    ]);
    let shown = json!([
        command("yes", "answer yes", false),
        values,
        command("no", "no", true)
    ]);
    let events = vec![message("$ask:hs.test", "ask", &shown)];
    let (mut account, _, _) = start("buttons-sent", events).await;
    let ask = row(&account, "ask");
    let shown = buttons(&ask);
    let at = (&ask, None);
    let pressed = |nth| shown.pressed(nth, ask.key).expect("a button");

    let (answer, over) = press(&mut account, at, pressed(0), Vec::new()).await;
    answer.expect("queued");
    assert_eq!(end(over).await, None);
    let said = |id: &str| json!({ "event_id": "$ask:hs.test", "button_id": id });
    let mut content = json!({
        "msgtype": "m.text",
        "body": "Clicked",
        "m.mentions": { "user_ids": [KNOWN] },
    });
    content[INVOCATION] = json!({ "command": "answer yes", "arguments": {} });
    content[PRESS] = said("yes");
    assert_eq!(sent(&account, "m.room.message", 1).await, [content]);

    // A button with a form goes out with what the form was given alone.
    let (answer, _) = press(&mut account, at, pressed(1), Vec::new()).await;
    assert_eq!(off(&answer), Some(Why::Changed), "{answer:?}");
    let days = vec![("days", Argument::Integer(3))];
    let (answer, over) = press(&mut account, at, pressed(1), days).await;
    answer.expect("queued");
    assert_eq!(end(over).await, None);
    let went = sent(&account, "m.room.message", 2).await;
    assert_eq!(went[1][INVOCATION]["arguments"], json!({ "days": 3 }));
    assert_eq!(went[1][PRESS], said("ban"));

    let (answer, over) = press(&mut account, at, pressed(2), Vec::new()).await;
    answer.expect("queued");
    assert_eq!(end(over).await, None);
    let mut content = json!({ "m.mentions": { "user_ids": [KNOWN] } });
    content[INVOCATION] = json!({ "command": "no", "arguments": {} });
    content[PRESS] = said("no");
    assert_eq!(sent(&account, HIDDEN, 1).await, [content]);
    account.stop().await;
}

/// A press on a message of a thread stays in the thread, and so does one on
/// the thread's root in the thread's timeline.
#[tokio::test(flavor = "multi_thread")]
async fn a_press_in_a_thread_stays_in_it() {
    let mut reply = message("$reply:hs.test", "reply", &json!([command("a", "a", true)]));
    reply["content"]["m.relates_to"] =
        json!({ "rel_type": "m.thread", "event_id": "$first:hs.test" });
    let server = Server::default();
    let mut account = start_on("buttons-thread", server.clone()).await;
    let root = row(&account, "first").key;
    let (done, thread) = oneshot::channel();
    account.command(Command::Threads(ThreadCommand::Resolve {
        room: account.room,
        row: root,
        done,
    }));
    let thread = account.answer(thread).await.expect("the thread's key");
    account.command(Command::Threads(ThreadCommand::Open {
        room: account.room,
        thread,
    }));
    account.settle().await;
    server.now().sync = Some(json!({ "pos": "2", "rooms": { ROOM: { "timeline": [reply] } } }));
    account
        .until(|account| {
            let mut rows = account.thread_rows.iter();
            rows.any(
                |row| matches!(&row.content, RowContent::Message { body, .. } if body == "reply"),
            )
        })
        .await;
    let reply = row_in(&account.thread_rows, "reply");
    let pressed = buttons(&reply).pressed(0, reply.key).expect("a button");
    let at = (&reply, Some(thread));
    let (answer, over) = press(&mut account, at, pressed, Vec::new()).await;
    answer.expect("queued");
    assert_eq!(end(over).await, None);
    let went = sent(&account, HIDDEN, 1).await;
    let relation = &went[0]["m.relates_to"];
    assert_eq!(relation["rel_type"], "m.thread");
    assert_eq!(relation["event_id"], "$first:hs.test");

    // The room's own timeline is no place to send it to.
    let pressed = buttons(&reply).pressed(0, reply.key).expect("a button");
    let to_room = |send: &mut BotCommandSend| send.thread = None;
    let (answer, _) = press_as(&mut account, at, pressed, Vec::new(), to_room).await;
    assert_eq!(off(&answer), Some(Why::Changed), "{answer:?}");
    account.stop().await;
}

/// Until a press was sent the same button takes no other, whoever asks, and
/// another button does.
#[tokio::test(flavor = "multi_thread")]
async fn a_press_on_its_way_takes_no_second() {
    let shown = json!([command("a", "a", true), command("b", "b", true)]);
    let events = vec![message("$ask:hs.test", "ask", &shown)];
    let (mut account, _, sends) = start("buttons-under-way", events).await;
    let slow = ResponseTemplate::new(200)
        .set_body_json(json!({ "event_id": "$slow:hs.test" }))
        .set_delay(Duration::from_secs(1));
    sends.0.lock().expect("one test").push(slow);
    let ask = row(&account, "ask");
    let shown = buttons(&ask);
    let at = (&ask, None);
    let pressed = |nth| shown.pressed(nth, ask.key).expect("a button");
    let (answer, over) = press(&mut account, at, pressed(0), Vec::new()).await;
    answer.expect("queued");
    let (answer, second) = press(&mut account, at, pressed(0), Vec::new()).await;
    assert_eq!(off(&answer), Some(Why::UnderWay), "{answer:?}");
    assert!(second.await.is_err(), "nothing went out that could end");
    let (answer, other) = press(&mut account, at, pressed(1), Vec::new()).await;
    answer.expect("queued");
    assert_eq!((end(over).await, end(other).await), (None, None));
    let (answer, over) = press(&mut account, at, pressed(0), Vec::new()).await;
    answer.expect("queued");
    assert_eq!(end(over).await, None);
    assert_eq!(sent(&account, HIDDEN, 3).await.len(), 3);
    account.stop().await;
}

/// What the homeserver refuses for good is taken out of the queue, which it
/// would hold up, and the reason is said.
#[tokio::test(flavor = "multi_thread")]
async fn a_press_that_is_refused_holds_nothing_up() {
    let shown = json!([command("a", "a", true)]);
    let events = vec![message("$ask:hs.test", "ask", &shown)];
    let (mut account, _, sends) = start("buttons-refused", events).await;
    let refused = ResponseTemplate::new(403)
        .set_body_json(json!({ "errcode": "M_FORBIDDEN", "error": "no" }));
    sends.0.lock().expect("one test").push(refused);
    let ask = row(&account, "ask");
    let pressed = buttons(&ask).pressed(0, ask.key).expect("a button");
    let at = (&ask, None);
    let (answer, over) = press(&mut account, at, pressed.clone(), Vec::new()).await;
    answer.expect("queued");
    let failure = end(over).await;
    assert!(failure.is_some(), "{failure:?}");
    let room = account.client.rooms().into_iter().next().expect("a room");
    let (waits, _) = room.send_queue().subscribe().await.expect("the queue");
    assert!(waits.is_empty(), "{}", waits.len());
    account.stop().await;
}

/// An edit that changes the button, takes it away or only came since sends
/// nothing for the button that was drawn.
#[tokio::test(flavor = "multi_thread")]
async fn a_press_on_what_was_edited_sends_nothing() {
    let shown = json!([command("a", "a", true), command("b", "b", true)]);
    let events = vec![message("$ask:hs.test", "ask", &shown)];
    let (mut account, server, _) = start("buttons-edited", events).await;
    let ask = row(&account, "ask");
    let shown = buttons(&ask);
    let new = json!({ "msgtype": "m.text", "body": "ask", BUTTONS: [command("b", "b", true)] });
    let mut edit = message("$edit:hs.test", "* ask", &json!([command("a", "a", true)]));
    edit["content"]["m.new_content"] = new;
    edit["content"]["m.relates_to"] =
        json!({ "rel_type": "m.replace", "event_id": "$ask:hs.test" });
    comes(&mut account, &server, vec![edit], |source| {
        source.latest_edit.is_some()
    })
    .await;
    let at = (&ask, None);
    for (nth, why) in [(0, Why::Changed), (1, Why::Changed)] {
        let pressed = shown.pressed(nth, ask.key).expect("a button");
        let (answer, _) = press(&mut account, at, pressed, Vec::new()).await;
        assert_eq!(off(&answer), Some(why), "{answer:?}");
    }
    let now = buttons(&row(&account, "ask"));
    let pressed = shown.pressed(1, ask.key).expect("a button").on(&now);
    let (answer, over) = press(&mut account, at, pressed, Vec::new()).await;
    answer.expect("its button is the same");
    assert_eq!(end(over).await, None);
    let went = sent(&account, HIDDEN, 1).await;
    assert_eq!(went[0][PRESS]["event_id"], "$ask:hs.test", "not the edit's");
    account.stop().await;
}

/// An edit that comes while the account still asks whether the press may go
/// counts as one that came before it (B1424).
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_during_the_questions_of_a_press_counts() {
    let (asks, is_asked) = oneshot::channel::<()>();
    let (edited, is_edited) = oneshot::channel::<()>();
    let pressed_yet = Arc::new(AtomicBool::new(false));
    let (route, mut asked) = RoomSettingsLookups::channel();
    let waits = Arc::clone(&pressed_yet);
    tokio::spawn(async move {
        let mut hold = Some((asks, is_edited));
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let sends = lookup
                .keys
                .iter()
                .any(|key| key == "writing.composer.confirm_send");
            if sends
                && waits.load(Ordering::SeqCst)
                && let Some((asks, is_edited)) = hold.take()
            {
                let _heard = asks.send(());
                let _edited = is_edited.await;
            }
            let answers = lookup.keys.iter().map(|key| match key.as_str() {
                "writing.composer.confirm_send" => Some(json!("never")),
                READ_ONLY => Some(json!(false)),
                _ => None,
            });
            let _answered = lookup.reply.send(answers.collect());
        }
    });
    let options = Options {
        room_settings: Some(route),
        ..Options::default()
    };
    let shown = json!([command("a", "a", true)]);
    let events = vec![message("$ask:hs.test", "ask", &shown)];
    let (mut account, server, _) = start_in("buttons-edited-late", events, options).await;
    let ask = row(&account, "ask");
    let pressed = buttons(&ask).pressed(0, ask.key).expect("a button");
    pressed_yet.store(true, Ordering::SeqCst);
    let (answer, _over) = pressing(&account, (&ask, None), pressed, Vec::new(), |_| {});
    let heard = tokio::time::timeout(STEP, is_asked).await;
    heard.expect("in time").expect("it asks before it sends");

    let mut edit = message("$edit:hs.test", "* ask", &shown);
    edit["content"]["m.new_content"] =
        json!({ "msgtype": "m.text", "body": "ask", BUTTONS: [command("a", "other", true)] });
    edit["content"]["m.relates_to"] =
        json!({ "rel_type": "m.replace", "event_id": "$ask:hs.test" });
    comes(&mut account, &server, vec![edit], |source| {
        source.latest_edit.is_some()
    })
    .await;
    edited.send(()).expect("the question waits");
    let answer = account.answer(answer).await;
    assert_eq!(off(&answer), Some(Why::Changed), "{answer:?}");
    assert_eq!(sent(&account, HIDDEN, 0).await, [] as [Value; 0]);
    account.stop().await;
}

/// A press on a message that is the root of a thread goes to the thread when
/// it was made there, and to the room when it was made in the room.
#[tokio::test(flavor = "multi_thread")]
async fn a_press_on_a_root_goes_where_it_was_made() {
    let shown = json!([command("a", "a", true)]);
    let events = vec![message("$ask:hs.test", "ask", &shown)];
    let (mut account, _, _) = start("buttons-root", events).await;
    let ask = row(&account, "ask");
    let (done, thread) = oneshot::channel();
    account.command(Command::Threads(ThreadCommand::Resolve {
        room: account.room,
        row: ask.key,
        done,
    }));
    let thread = account.answer(thread).await.expect("the thread's key");
    let pressed = buttons(&ask).pressed(0, ask.key).expect("a button");
    let at = (&ask, None);
    for goes in [Some(thread), None] {
        let there = |send: &mut BotCommandSend| send.thread = goes;
        let (answer, over) = press_as(&mut account, at, pressed.clone(), Vec::new(), there).await;
        answer.expect("queued");
        assert_eq!(end(over).await, None);
    }
    let went = sent(&account, HIDDEN, 2).await;
    assert_eq!(went[0]["m.relates_to"]["event_id"], "$ask:hs.test");
    assert_eq!(went[1].get("m.relates_to"), None);
    account.stop().await;
}

/// The account sends the button's own command to who wrote its message, and
/// nothing once the message is deleted.
#[tokio::test(flavor = "multi_thread")]
async fn a_press_is_the_buttons_own_or_nothing() {
    let shown = json!([command("a", "a", true)]);
    let events = vec![message("$ask:hs.test", "ask", &shown)];
    let (mut account, server, _) = start("buttons-own", events).await;
    let ask = row(&account, "ask");
    let at = (&ask, None);
    let pressed = buttons(&ask).pressed(0, ask.key).expect("a button");
    let named = |send: &mut BotCommandSend| send.name = "b".into();
    let (answer, _) = press_as(&mut account, at, pressed.clone(), Vec::new(), named).await;
    assert_eq!(off(&answer), Some(Why::Changed), "{answer:?}");
    let other = |send: &mut BotCommandSend| send.bot = UserKey(send.bot.0 + 1_000);
    let (answer, _) = press_as(&mut account, at, pressed.clone(), Vec::new(), other).await;
    assert_eq!(off(&answer), Some(Why::Changed), "{answer:?}");

    let deleted = json!({
        "type": "m.room.redaction",
        "event_id": "$gone:hs.test",
        "sender": KNOWN,
        "origin_server_ts": 3_000,
        "redacts": "$ask:hs.test",
        "content": { "redacts": "$ask:hs.test" },
    });
    server.now().sync = Some(json!({ "pos": "3", "rooms": { ROOM: { "timeline": [deleted] } } }));
    let key = ask.key;
    account
        .until(|account| {
            let mut rows = account.rows.iter().filter(|row| row.key == key);
            rows.all(|row| !matches!(row.content, RowContent::Message { .. }))
        })
        .await;
    let (answer, _) = press(&mut account, at, pressed, Vec::new()).await;
    assert_eq!(off(&answer), Some(Why::Changed), "{answer:?}");
    account.stop().await;
}

/// The power level asked for is that of the event which goes out.
#[tokio::test(flavor = "multi_thread")]
async fn a_press_needs_the_right_to_send_its_event() {
    let shown = json!([command("a", "a", true), command("b", "b", false)]);
    let levels = json!({
        "type": "m.room.power_levels",
        "state_key": "",
        "event_id": "$levels:hs.test",
        "sender": KNOWN,
        "origin_server_ts": 1_500,
        "content": { "events": { HIDDEN: 50 } },
    });
    let events = vec![message("$ask:hs.test", "ask", &shown)];
    let (mut account, server, _) = start("buttons-levels", events).await;
    let state = json!({ ROOM: { "required_state": [levels], "timeline": [
        message("$last:hs.test", "last", &shown),
    ] } });
    server.now().sync = Some(json!({ "pos": "3", "rooms": state }));
    account
        .until(|account| {
            let mut rows = account.rows.iter();
            rows.any(
                |row| matches!(&row.content, RowContent::Message { body, .. } if body == "last"),
            )
        })
        .await;
    let ask = row(&account, "ask");
    let at = (&ask, None);
    let pressed = |nth| buttons(&ask).pressed(nth, ask.key).expect("a button");
    let (answer, _) = press(&mut account, at, pressed(0), Vec::new()).await;
    assert_eq!(off(&answer), Some(Why::CannotWrite), "{answer:?}");
    let (answer, over) = press(&mut account, at, pressed(1), Vec::new()).await;
    answer.expect("a message may go");
    assert_eq!(end(over).await, None);
    account.stop().await;
}

/// An error that may pass keeps the button under way, and the press goes out
/// once it has.
#[tokio::test(flavor = "multi_thread")]
async fn a_press_outlasts_an_error_that_may_pass() {
    let shown = json!([command("a", "a", true)]);
    let events = vec![message("$ask:hs.test", "ask", &shown)];
    let (mut account, _, sends) = start("buttons-passes", events).await;
    let down = || ResponseTemplate::new(502);
    sends
        .0
        .lock()
        .expect("one test")
        .extend(std::iter::repeat_with(down).take(20));
    let ask = row(&account, "ask");
    let at = (&ask, None);
    let pressed = buttons(&ask).pressed(0, ask.key).expect("a button");
    let room = account.client.rooms().into_iter().next().expect("a room");
    let (_, mut updates) = room.send_queue().subscribe().await.expect("the queue");
    let (answer, over) = press(&mut account, at, pressed.clone(), Vec::new()).await;
    answer.expect("queued");
    loop {
        let update = tokio::time::timeout(STEP, updates.recv()).await;
        let update = update.expect("in time").expect("an update");
        if let RoomSendQueueUpdate::SendError { is_recoverable, .. } = update {
            assert!(is_recoverable);
            break;
        }
    }
    let (answer, _) = press(&mut account, at, pressed, Vec::new()).await;
    assert_eq!(off(&answer), Some(Why::UnderWay), "{answer:?}");
    sends.0.lock().expect("one test").clear();
    room.send_queue().set_enabled(true);
    assert_eq!(end(over).await, None);
    account.stop().await;
}

/// The pictures on the buttons of a message's newest revision are in its row,
/// each once, by the address that the button has: one of the homeserver's and
/// an encrypted one, and none from anywhere else (D923).
#[tokio::test(flavor = "multi_thread")]
async fn pictures_on_buttons_are_in_the_row() {
    let icon = |id: &str, icon: Value| {
        let mut button = command(id, "go", false);
        button["icon"] = icon;
        button
    };
    let file = json!({
        "url": "mxc://hs.test/locked",
        "v": "v2",
        "key": {
            "kty": "oct", "key_ops": ["encrypt", "decrypt"], "alg": "A256CTR", "ext": true,
            "k": "aWF6-32KGYaC3A_FEUCk1Bt0JA37zP0wrStgmdCaW-0",
        },
        "iv": "w+sE15fzSc0AAAAAAAAAAA",
        "hashes": { "sha256": "fdSLu/YkRx3Wyh3KQabP3rd6+SFiKg5lsJZQHtkSAYA" },
    });
    let list = json!([
        icon("a", json!({ "url": "mxc://hs.test/plain" })),
        icon("b", json!({ "url": "mxc://hs.test/plain" })),
        icon("c", json!({ "file": file })),
        icon("d", json!({ "url": "https://a.example/a.png" })),
        icon("e", json!({ "file": { "url": "mxc://hs.test/broken" } })),
        icon(
            "f",
            json!({ "emoji": "\u{1f98a}", "url": "mxc://hs.test/beside" })
        ),
    ]);
    let events = vec![message("$bot:hs.test", "pick", &list)];
    let (account, _server, _sends) = start("button-pictures", events).await;
    let row = row(&account, "pick");
    let emoji = &row.source.as_deref().expect("its source").emoji;
    let known: Vec<&str> = emoji.iter().map(|emoji| &*emoji.uri).collect();
    let there = ["plain", "locked", "beside"].map(|name| format!("mxc://hs.test/{name}"));
    assert_eq!(known, there);
    let icons = buttons(&row).drawn;
    let icons: Vec<_> = icons.iter().map(|(_, button)| &button.icon).collect();
    let picture = |at: usize| Some(&*icons[at].as_ref()?.picture.as_ref()?.uri);
    let found = [0, 1, 2, 3, 4, 5].map(picture);
    let [plain, locked, beside] = [0, 1, 2].map(|at| Some(known[at]));
    assert_eq!(found, [plain, plain, locked, None, None, beside]);
    assert!(icons[5].as_ref().is_some_and(|icon| icon.emoji.is_some()));
    assert!(!format!("{row:?}").contains("mxc://"));
    account.stop().await;
}
