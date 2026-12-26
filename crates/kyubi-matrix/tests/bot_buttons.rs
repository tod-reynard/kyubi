// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the buttons under a bot's message (D921) through a started
//! actor, on the server of `bots.rs`: what goes out for a press and where, and
//! what a press that is out of date, or whose last one is still on its way,
//! is told. How buttons are read is tested in `account/buttons.rs`. Every
//! identifier is synthetic.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use eyeball_im::Vector;
use kyubi_core::bot_button::Why;
use kyubi_matrix::account::actor::{AccountHandle as _, Command, SendError};
use kyubi_matrix::account::bots::{Argument, BotCommandSend, ButtonPress};
use kyubi_matrix::account::buttons::{Buttons, Does, Pressed};
use kyubi_matrix::account::rows::{RowContent, SendFailure, TimelineRow};
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::account::threads::{ThreadCommand, ThreadKey};
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, Respond, ResponseTemplate};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::actor_timelines::{Account, ROOM, STEP};
use crate::bots::{HIDDEN, INVOCATION, KNOWN, Server, sent, start_on};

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
    let server = Server::default();
    let mut account = start_on(name, server.clone()).await;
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
    let command = match &pressed.button.does {
        Does::Command(command) => Some(command.clone()),
        _ => None,
    };
    let command = command.expect("a command's button");
    let (over, is_over) = oneshot::channel();
    let (done, answer) = oneshot::channel();
    let acct = account.handle.acct();
    account.command(Command::SendToBot(BotCommandSend {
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
        button: Some(ButtonPress { pressed, over }),
        done,
    }));
    (account.answer(answer).await, is_over)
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

/// A press on a message of a thread stays in the thread, also when the thread
/// is not open.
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
