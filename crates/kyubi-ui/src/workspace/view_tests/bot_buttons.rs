// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the buttons that bots put under their messages
//! (`buttons.rs`, `button_form.rs`, `to_bot.rs`, D921), with a fake account:
//! what is drawn and said of them, that the pointer, the keys, the menu and
//! the palette press the same one, what each kind asks first, what the bot is
//! sent from a room and from a thread, and what keeps a press from going.

use std::sync::{Arc, Mutex, MutexGuard};

use eyeball_im::VectorDiff;
use gpui::{Entity, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point, px};
use kyubi_core::gate::{GateReason, Resolution, ServerTier};
use kyubi_core::layout::OpenKind;
use kyubi_feature_api::ModuleId;
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command, SendError};
use kyubi_matrix::account::bots::{Argument, BotCommandSend};
use kyubi_matrix::account::previews::{PreviewAnswer, PreviewKey, PreviewPixels};
use kyubi_matrix::account::rows::{
    RoomKey, RowEmoji, RowKey, RowSource, RowThread, SendFailure, SendState, TimelineRow, UserKey,
};
use kyubi_matrix::account::threads::{ThreadEvent, ThreadKey};
use kyubi_matrix::storage::AcctId;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::super::context_menu_tests::{drawn, entries, pick, right_click};
use super::super::threads::actions as threads_actions;
use super::super::{Workspace, button_form_actions as form};
use super::rich::{draw, html_row};
use super::{click, feed, waiting, workspace};
use crate::accounts::SelectRow;

pub(super) const ROOM: RoomKey = RoomKey(1);
const THREAD: ThreadKey = ThreadKey(7);
pub(super) const BOT: UserKey = UserKey(11);
const BUTTONS: &str = "com.beeper.msc4604.buttons";

/// A press as the account got it.
#[derive(Clone, Debug, PartialEq)]
struct Got {
    row: RowKey,
    name: String,
    arguments: Vec<(String, Argument)>,
    body: String,
    thread: Option<ThreadKey>,
    shown_in: Option<ThreadKey>,
    hidden: bool,
    confirmed: bool,
}

/// What the fake account was sent, and how it answers.
#[derive(Default)]
struct Asked {
    sent: Vec<Got>,
    /// What the next presses are answered with; then they are queued.
    refusals: Vec<SendError>,
    /// Whether what is queued stays on its way until the test ends it.
    held: bool,
    /// The pictures that were asked for.
    pictures: Vec<PreviewKey>,
    under_way: Vec<oneshot::Sender<Option<SendFailure>>>,
}

struct Account {
    acct: AcctId,
    asked: Arc<Mutex<Asked>>,
}

impl Account {
    fn asked(&self) -> MutexGuard<'_, Asked> {
        self.asked.lock().expect("one test")
    }

    /// Notes what is sent and answers it as the test wants.
    fn answer(&self, send: BotCommandSend) {
        let mut asked = self.asked();
        assert_eq!((send.bot, send.room), (BOT, ROOM));
        let button = send.button.expect("a button's");
        asked.sent.push(Got {
            row: button.pressed.row,
            name: send.name.to_string(),
            arguments: send
                .arguments
                .into_iter()
                .map(|(key, value)| (key.to_string(), value))
                .collect(),
            body: send.body,
            thread: send.thread,
            shown_in: button.shown_in,
            hidden: send.hidden,
            confirmed: send.send_as.confirmed_for == Some(self.acct),
        });
        let refusal = (!asked.refusals.is_empty()).then(|| asked.refusals.remove(0));
        if refusal.is_none() {
            if asked.held {
                asked.under_way.push(button.over);
            } else {
                let _told = button.over.send(None);
            }
        }
        let _answered = send.done.send(refusal.map_or(Ok(()), Err));
    }
}

impl AccountHandle for Account {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match command {
            Command::SendToBot(send) => self.answer(send),
            Command::LoadPreviews { wants } => {
                let wants = wants.iter().map(|want| want.preview);
                self.asked().pictures.extend(wants);
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A message of the bot with `buttons`.
pub(super) fn message(key: u64, buttons: &Value) -> TimelineRow {
    revision(key, &format!("$e{key}:example.org"), buttons)
}

/// The same as its revision `event` has it.
fn revision(key: u64, event: &str, buttons: &Value) -> TimelineRow {
    let mut row = html_row(key, "What now?", "What now?");
    let event = json!({
        "type": "m.room.message",
        "event_id": event,
        "sender": "@fox:example.org",
        "content": { "msgtype": "m.text", "body": "What now?", BUTTONS: buttons },
    });
    let source = row.source.as_deref().cloned().expect("a source");
    row.source = Some(Arc::new(RowSource {
        original: Some(Arc::from(event.to_string())),
        ..source
    }));
    row.sender = Some(BOT);
    row.sender_name = "Fox".to_owned();
    row.sender_id = Some("@fox:example.org".to_owned());
    row
}

pub(super) fn button(label: &str, action: &Value) -> Value {
    json!({ "id": label, "label": label, "action": action })
}

pub(super) fn command(name: &str) -> Value {
    json!({ "type": "command", "command": name })
}

/// A button whose command takes a required word of three, an optional number
/// that the bot proposes, and a required text.
fn asks() -> Value {
    let kind = |kind: &str| json!({ "schema_type": "primitive", "type": kind });
    let word = |word: &str| json!({ "schema_type": "literal", "value": word });
    json!({
        "id": "form",
        "label": "Paint",
        "action": {
            "type": "command",
            "command": "paint",
            "parameters": [
                {
                    "key": "color",
                    "schema": {
                        "schema_type": "union",
                        "variants": [word("red"), word("sea green"), word("white")],
                    },
                },
                { "key": "days", "schema": kind("integer"), "optional": true, "static_default_value": 3 },
                { "key": "why", "schema": kind("string") },
            ],
        },
    })
}

pub(super) struct Window<'a> {
    pub(super) ws: Entity<Workspace>,
    pub(super) cx: &'a mut VisualTestContext,
    asked: Arc<Mutex<Asked>>,
    edits: usize,
}

impl<'a> Window<'a> {
    /// A window on the room, whose bot wrote message 5 with `buttons`, which
    /// is selected.
    pub(super) fn new(cx: &'a mut TestAppContext, buttons: &Value) -> Self {
        let asked = Arc::<Mutex<Asked>>::default();
        let handle = Account {
            acct: AcctId::new_random(),
            asked: Arc::clone(&asked),
        };
        cx.update(|cx| crate::features::install(Modules::collect(), cx));
        let (ws, cx) = workspace(cx, Arc::new(handle));
        let edits = 0;
        let mut window = Self {
            ws,
            cx,
            asked,
            edits,
        };
        window.ws.update_in(window.cx, |ws, window, cx| {
            ws.open_room(0, ROOM, OpenKind::Target, window, cx);
        });
        window.switch(true);
        let value = message(5, buttons);
        feed(&window.ws, window.cx, vec![VectorDiff::PushBack { value }]);
        window.select(5);
        window
    }

    fn asked(&self) -> MutexGuard<'_, Asked> {
        self.asked.lock().expect("one test")
    }

    pub(super) fn switch(&mut self, active: bool) {
        let reason = if active {
            GateReason::Active(ServerTier::Unstable)
        } else {
            GateReason::Flag
        };
        let resolution = Resolution {
            active,
            tier: ServerTier::Unstable,
            reason,
        };
        self.ws.update(self.cx, |ws, cx| {
            let module = (ModuleId::new("bots"), resolution);
            ws.features.set_room_resolutions(0, ROOM, vec![module]);
            cx.notify();
        });
        self.settle();
    }

    /// Has the bot edit message 5 into one with `buttons`.
    fn edited(&mut self, buttons: &Value) {
        self.edits += 1;
        let event = format!("$edit{}:example.org", self.edits);
        let value = revision(5, &event, buttons);
        feed(&self.ws, self.cx, vec![VectorDiff::Set { index: 0, value }]);
        self.settle();
    }

    pub(super) fn settle(&mut self) {
        self.cx.run_until_parked();
        draw(self.cx);
        self.cx.run_until_parked();
    }

    fn select(&mut self, row: u64) {
        self.cx.dispatch_action(SelectRow { row });
        self.settle();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.settle();
    }

    fn typed(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.settle();
    }

    fn click(&mut self, end: &str) {
        click(self.cx, end);
        self.settle();
    }

    /// Opens a thread that holds message 5 with `buttons`, and selects it.
    fn in_thread(&mut self, buttons: &Value) {
        self.ws.update_in(self.cx, |ws, window, cx| {
            let from = ws.layout.focused_panel();
            ws.open_thread(from, 0, ROOM, THREAD, window, cx);
        });
        self.settle();
        self.ws.update(self.cx, |ws, cx| {
            let event = ThreadEvent::Timeline {
                room: ROOM,
                thread: THREAD,
                diffs: vec![VectorDiff::Reset {
                    values: std::iter::once(message(5, buttons)).collect(),
                }],
            };
            ws.threads.apply(0, event);
            ws.data_revision += 1;
            cx.notify();
        });
        self.settle();
        self.cx
            .dispatch_action(threads_actions::SelectRow { row: 5 });
        self.settle();
    }

    /// Every label in the accessibility tree.
    pub(super) fn tree(&mut self) -> String {
        draw(self.cx);
        self.cx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("the tree is there")
    }

    /// The status line, or else the notice.
    fn said(&mut self) -> Option<String> {
        self.cx.update(|_, cx| {
            let ws = self.ws.read(cx);
            let status = ws.status.as_deref().map(str::to_owned);
            status.or_else(|| ws.notice.as_ref().map(ToString::to_string))
        })
    }

    fn form_open(&mut self) -> bool {
        self.cx
            .update(|_, cx| !self.ws.read(cx).buttons.forms.is_empty())
    }

    fn question(&mut self) -> bool {
        self.cx.update(|_, cx| {
            let ws = self.ws.read(cx);
            ws.link_asking(ws.layout.focused_panel().raw())
        })
    }
}

fn got(name: &str, arguments: &[(&str, Argument)], body: &str) -> Got {
    Got {
        row: RowKey(5),
        name: name.to_owned(),
        arguments: arguments
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect(),
        body: body.to_owned(),
        thread: None,
        shown_in: None,
        hidden: false,
        confirmed: false,
    }
}

fn text(text: &str) -> Argument {
    Argument::Text(text.into())
}

/// The pointer, a key, the message's menu and the palette's action press the
/// same button, and leave the draft alone. A click selects its message.
#[gpui::test]
fn every_way_presses_the_same_button(cx: &mut TestAppContext) {
    let two = json!([button("Yes", &command("yes")), button("No", &command("no"))]);
    let mut w = Window::new(cx, &two);
    let value = message(6, &json!([button("Later", &command("later"))]));
    feed(&w.ws, w.cx, vec![VectorDiff::PushBack { value }]);
    let no = got("no", &[], "Clicked “No”");
    let later = Got {
        row: RowKey(6),
        ..got("later", &[], "Clicked “Later”")
    };
    w.select(5);
    w.keys("b 2");
    w.click(".row.6.button.1");
    w.keys("b 1");
    w.click(".row.5.button.2");
    assert_eq!(
        w.asked().sent,
        [no.clone(), later.clone(), later, no.clone()]
    );
    w.asked().sent.clear();

    w.cx.dispatch_action(super::super::buttons_actions::PressButton::nth(2));
    let at = drawn(w.cx, "kyubi.panel.timeline.", ".row.5.button.1");
    right_click(w.cx, at);
    draw(w.cx);
    let buttons = entries(&w.ws, w.cx).into_iter();
    assert_eq!(buttons.filter(|id| *id == "button").count(), 2);
    assert!(w.tree().contains("Press “No”"));
    pick(w.cx, "button_2");
    w.settle();
    assert_eq!(w.asked().sent, [no.clone(), no]);
    let offered = w.cx.update(|_, cx| {
        let offer =
            w.ws.read(cx)
                .palette_offer(None, crate::palette::Listing::Actions, cx);
        offer
            .buttons
            .into_iter()
            .map(|(_, name)| name.label)
            .collect::<Vec<_>>()
    });
    assert_eq!(offered, ["Yes", "No"]);
}

/// What a button does is in its label, and why one does nothing too; no
/// label holds an identifier that the bot wrote.
#[gpui::test]
fn labels_say_what_a_press_does(cx: &mut TestAppContext) {
    let mut hidden = button("Quiet", &command("shh"));
    hidden["action"]["hide_invocation"] = json!(true);
    let mut theirs = button("Theirs", &command("theirs"));
    theirs["target_users"] = json!(["@carol:example.org"]);
    let all = json!([
        button("Yes @carol:example.org", &command("yes")),
        hidden,
        asks(),
        button("Site", &json!({ "type": "link", "url": "https://fox.example/" })),
        button("Code", &json!({ "type": "copy", "text": "abc" })),
        { "id": "off", "label": "Off" },
        button("Dance", &json!({ "type": "dance" })),
        theirs,
        button("File", &json!({ "type": "link", "url": "file:///etc/passwd" })),
    ]);
    let mut w = Window::new(cx, &all);
    let tree = w.tree();
    for said in [
        ": Sends /yes to the bot Fox as a message",
        "Quiet: Sends /shh to the bot Fox. No message shows it, but the room gets it as an event",
        "Paint: Asks for values, then sends /paint to the bot Fox as a message",
        "Site: Opens a link",
        "Code: Copies a text, which is shown first",
        "Off: The bot switched this button off",
        "Dance: Kyubi does not know what this button does",
        "Theirs: This button is for somebody else",
        "File: Kyubi does not open an address like this one",
    ] {
        assert!(tree.contains(said), "{said}");
    }
    // A picture may be any short text.
    let signs = json!([{ "id": "a", "icon": { "emoji": "@carol:hs.test" } }]);
    w.edited(&signs);
    let tree = [tree, w.tree()].concat();
    w.edited(&all);
    assert!(!tree.contains("@carol") && !tree.contains("@fox") && !tree.contains("$e5"));

    for (keys, said) in [
        ("b 6", "Refused: the bot switched this button off"),
        ("b 7", "Refused: Kyubi does not know what this button does"),
        ("b 8", "Refused: this button is for somebody else"),
        (
            "b 9",
            "Refused: Kyubi does not open an address like this one",
        ),
    ] {
        w.keys(keys);
        assert_eq!(w.said().as_deref(), Some(said));
    }
    w.click(".button.8");
    assert_eq!(w.asked().sent, []);
    w.keys("b 2");
    assert!(w.asked().sent.iter().all(|sent| sent.hidden));
    assert_eq!(
        w.said().as_deref(),
        Some("Sent to the bot Fox. This command leaves no message in the room")
    );
}

/// An address is asked about like any link, and a text is shown whole before
/// it is copied, with what is not seen of it named.
#[gpui::test]
fn a_link_and_a_text_ask_first(cx: &mut TestAppContext) {
    let site = "https://fox.example/den";
    let held = |w: &mut Window<'_>| w.cx.read_from_clipboard().and_then(|item| item.text());
    let copied = "one\u{200b}two\nthree";
    let two = json!([
        button("Site", &json!({ "type": "link", "url": site })),
        button("Code", &json!({ "type": "copy", "text": copied })),
    ]);
    let mut w = Window::new(cx, &two);
    w.keys("b 1");
    assert!(w.question());
    w.keys("escape");
    assert!(!w.question());
    assert_eq!(held(&mut w), None);
    // The account has no network policy here, so that the question is whether
    // to copy the link; which one is asked is `links.rs`'s to test.
    w.click(".button.1");
    w.keys("enter");
    assert_eq!(held(&mut w).as_deref(), Some(site));
    assert_eq!(w.said().as_deref(), Some("Link copied"));

    w.keys("b 2");
    assert!(w.question());
    let tree = w.tree();
    assert!(tree.contains("Copy this text? A bot wrote it"), "{tree}");
    assert_eq!(held(&mut w).as_deref(), Some(site));
    w.keys("enter");
    assert_eq!(held(&mut w).as_deref(), Some(copied));
    assert_eq!(w.said().as_deref(), Some("Text copied"));
    assert_eq!(w.asked().sent, []);
}

/// A press that is on its way takes no second one, also where the bot edits
/// its message meanwhile; once it was sent the button can be pressed again,
/// and one that the homeserver refuses is told.
#[gpui::test]
fn a_press_under_way_takes_no_second_one(cx: &mut TestAppContext) {
    let one = json!([button("Yes", &command("yes")), button("No", &command("no"))]);
    let mut w = Window::new(cx, &one);
    w.asked().held = true;
    w.keys("b 1");
    w.keys("b 1");
    let waits = "Refused: your last press is still on its way";
    assert_eq!(w.said().as_deref(), Some(waits));
    w.edited(&json!([
        button("No", &command("no")),
        button("Yes", &command("yes"))
    ]));
    w.keys("b 2");
    assert_eq!(w.said().as_deref(), Some(waits));
    w.keys("b 1");
    assert_eq!(w.asked().sent.len(), 2, "the other button is free");
    let first = w.asked().under_way.remove(0);
    first.send(None).expect("it is waited for");
    w.settle();
    w.keys("b 2");
    assert_eq!(w.asked().sent.len(), 3);
    let last = w.asked().under_way.remove(1);
    let refused = SendFailure::Other;
    last.send(Some(refused)).expect("it is waited for");
    w.settle();
    let why = format!("The bot did not get your press: {}", refused.text());
    assert_eq!(w.said(), Some(why));
}

/// What the account refuses is said, and `composer.confirm_send` asks before
/// a press as before a message.
#[gpui::test]
fn a_press_is_refused_or_asked_about(cx: &mut TestAppContext) {
    let mut w = Window::new(cx, &json!([button("Yes", &command("yes"))]));
    let why = kyubi_core::bot_button::Why::Changed;
    w.asked().refusals = vec![SendError::ButtonOff(why), SendError::ConfirmSend];
    w.keys("b 1");
    let said = "Refused: the bot has changed this button since";
    assert_eq!(w.said().as_deref(), Some(said));
    assert!(w.asked().under_way.is_empty());
    w.keys("b 1");
    let (what, asked) = waiting(&w.ws, w.cx).expect("it waits");
    assert_eq!(what, "bot_command");
    assert!(
        asked.starts_with("Send as Account 1 to the bot Fox? "),
        "{asked}"
    );
    w.keys("enter");
    assert_eq!(waiting(&w.ws, w.cx), None);
    let confirmed: Vec<bool> = w.asked().sent.iter().map(|sent| sent.confirmed).collect();
    assert_eq!(confirmed, [false, false, true]);
}

/// The form by keys alone: it proposes what the bot does, goes to the first
/// field that holds it back, and sends each value with its key.
#[gpui::test]
fn a_form_is_filled_by_keys(cx: &mut TestAppContext) {
    let mut w = Window::new(cx, &json!([asks()]));
    w.keys("b 1");
    assert!(w.form_open());
    assert!(
        w.tree()
            .contains("Paint asks for values, which go to the bot Fox")
    );
    w.keys("ctrl-enter");
    assert!(w.tree().contains("Needs a value"), "a color is required");
    w.typed("blue");
    w.keys("ctrl-enter");
    assert!(w.tree().contains("Takes one of red, sea green"));
    w.keys("ctrl-a backspace alt-down alt-down alt-down alt-up");
    w.keys("enter");
    // What the bot proposes is selected, so that this replaces it.
    w.typed("x");
    w.keys("tab");
    w.typed("no reason, at all");
    w.keys("enter");
    assert!(w.tree().contains("Takes a whole number"));
    // As is what holds it back.
    w.typed("7");
    w.keys("enter enter");
    assert!(!w.form_open());
    let arguments = [
        ("color", text("sea green")),
        ("days", Argument::Integer(7)),
        ("why", text("no reason, at all")),
    ];
    let body = "Clicked “Paint” (color: sea green, days: 7, why: no reason, at all)";
    assert_eq!(w.asked().sent, [got("paint", &arguments, body)]);
    // The keys are the messages' again.
    w.keys("b 1");
    assert!(w.form_open());
    w.keys("escape");
    assert!(!w.form_open());
    assert_eq!(w.asked().sent.len(), 1);
}

/// The form by the pointer: a value is chosen by a click, and an optional
/// field that is emptied is not sent.
#[gpui::test]
fn a_form_is_filled_by_the_pointer(cx: &mut TestAppContext) {
    let mut w = Window::new(cx, &json!([asks()]));
    w.click(".row.5.button.1");
    w.click(".button_form.field.1.value.3");
    w.cx.dispatch_action(form::Next);
    w.settle();
    w.keys("ctrl-a backspace tab");
    w.typed("snow");
    w.click(".button_form.send");
    let arguments = [("color", text("white")), ("why", text("snow"))];
    let body = "Clicked “Paint” (color: white, why: snow)";
    assert_eq!(w.asked().sent, [got("paint", &arguments, body)]);
    w.click(".row.5.button.1");
    w.click(".button_form.cancel");
    assert!(!w.form_open());
}

/// A form stays sendable while the bot edits what its message says, and sends
/// nothing once the button is another; it keeps what was typed.
#[gpui::test]
fn a_form_is_of_the_button_it_was_opened_on(cx: &mut TestAppContext) {
    let mut w = Window::new(cx, &json!([asks()]));
    let fill = |w: &mut Window<'_>| {
        w.keys("b 1 alt-down tab tab");
        w.typed("snow");
    };
    fill(&mut w);
    w.edited(&json!([button("Other", &command("other")), asks()]));
    w.keys("enter");
    assert!(!w.form_open());
    assert_eq!(w.asked().sent.len(), 1);

    w.edited(&json!([asks()]));
    fill(&mut w);
    let mut other = asks();
    other["action"]["command"] = json!("burn");
    for now in [json!([other]), json!([button("Other", &command("other"))])] {
        w.edited(&now);
        w.keys("enter");
        assert!(w.form_open());
        let said = "Refused: the bot has changed this button since";
        assert_eq!(w.said().as_deref(), Some(said));
    }
    assert_eq!(w.asked().sent.len(), 1);
}

/// A press in a thread goes to the thread.
#[gpui::test]
fn a_press_in_a_thread_goes_there(cx: &mut TestAppContext) {
    let mut w = Window::new(cx, &json!([button("Yes", &command("yes"))]));
    w.in_thread(&json!([asks(), button("No", &command("no"))]));
    w.keys("b 2");
    w.keys("b 1 alt-down tab tab");
    w.typed("snow");
    w.keys("enter");
    let there = |got: Got| Got {
        thread: Some(THREAD),
        shown_in: Some(THREAD),
        ..got
    };
    let arguments = [
        ("color", text("red")),
        ("days", Argument::Integer(3)),
        ("why", text("snow")),
    ];
    let body = "Clicked “Paint” (color: red, days: 3, why: snow)";
    assert_eq!(
        w.asked().sent,
        [
            there(got("no", &[], "Clicked “No”")),
            there(got("paint", &arguments, body)),
        ]
    );
}

/// Nothing is drawn or pressed where the switch is off, and a message that is
/// not sent yet or has no buttons says so.
#[gpui::test]
fn no_buttons_where_there_are_none(cx: &mut TestAppContext) {
    let mut w = Window::new(cx, &json!([button("Yes", &command("yes"))]));
    let list = r#""label": "Buttons""#;
    assert!(w.tree().contains(list));
    w.keys("b 2");
    let said = "Refused: the message has no button at that place";
    assert_eq!(w.said().as_deref(), Some(said));
    w.switch(false);
    assert!(!w.tree().contains(list));
    w.keys("b 1");
    let said = "Refused: the message has no buttons";
    assert_eq!(w.said().as_deref(), Some(said));
    w.switch(true);
    w.edited(&json!([]));
    assert!(!w.tree().contains(list));
    let mut own = message(5, &json!([button("Yes", &command("yes"))]));
    own.source = None;
    own.send_state = SendState::Sending;
    feed(
        &w.ws,
        w.cx,
        vec![VectorDiff::Set {
            index: 0,
            value: own,
        }],
    );
    assert!(!w.tree().contains(list));
    assert_eq!(w.asked().sent, []);
}

/// A menu and the palette press the button they named, and nothing once the
/// bot has edited its message since they were opened.
#[gpui::test]
fn what_was_offered_before_an_edit_presses_nothing(cx: &mut TestAppContext) {
    let (yes, no) = (button("Yes", &command("yes")), button("No", &command("no")));
    let mut w = Window::new(cx, &json!([yes, no]));
    let at = drawn(w.cx, "kyubi.panel.timeline.", ".row.5.button.1");
    right_click(w.cx, at);
    draw(w.cx);
    let offered = w.cx.update(|_, cx| {
        let ws = w.ws.read(cx);
        ws.palette_offer(None, crate::palette::Listing::Actions, cx)
    });
    w.edited(&json!([no, yes]));
    draw(w.cx);
    pick(w.cx, "button_2");
    w.settle();
    let said = "Refused: the bot has edited this message since";
    assert_eq!(w.said().as_deref(), Some(said));
    let (press, _) = offered.buttons.into_iter().next().expect("a button");
    w.cx.dispatch_action(press);
    w.settle();
    assert_eq!(w.said().as_deref(), Some(said));
    assert_eq!(w.asked().sent, []);
    w.keys("b 1");
    assert_eq!(w.asked().sent, [got("no", &[], "Clicked “No”")]);
}

/// What the account refuses leaves the form open with what was typed, and so
/// does the user who does not confirm the send, once they press again.
#[gpui::test]
fn a_form_that_is_not_sent_keeps_its_values(cx: &mut TestAppContext) {
    let mut w = Window::new(cx, &json!([asks()]));
    let why = kyubi_core::bot_button::Why::CannotWrite;
    w.asked().refusals = vec![SendError::ButtonOff(why), SendError::ConfirmSend];
    w.keys("b 1 alt-down tab tab");
    w.typed("snow");
    w.keys("enter");
    let said = "Refused: this account may not write in this room";
    assert_eq!(w.said().as_deref(), Some(said));
    assert!(w.form_open());
    assert!(w.tree().contains("snow"));
    // The keys are in the form again.
    w.keys("ctrl-enter");
    assert!(!w.form_open());
    assert!(waiting(&w.ws, w.cx).is_some());
    w.keys("escape");
    assert_eq!(waiting(&w.ws, w.cx), None);
    w.keys("b 1");
    assert!(w.tree().contains("snow"));
    w.keys("ctrl-enter");
    assert!(!w.form_open());
    assert_eq!(w.asked().sent.len(), 3);
    w.keys("b 1");
    assert!(!w.tree().contains("snow"), "it was sent");
}

/// A button of a message that is in a thread writes in the thread, also where
/// the message stands in the room's timeline. Where the thread's first message
/// was opened with another account's keys, that is asked in the thread alone.
#[gpui::test]
fn a_reply_shown_in_the_room_is_answered_in_its_thread(cx: &mut TestAppContext) {
    let mut w = Window::new(cx, &json!([]));
    let mut value = message(5, &json!([button("Yes", &command("yes"))]));
    value.thread = Some(RowThread::Reply { thread: THREAD });
    feed(&w.ws, w.cx, vec![VectorDiff::Set { index: 0, value }]);
    w.settle();
    w.asked().refusals = vec![SendError::NeedsConfirmation];
    w.keys("b 1");
    let said = w.said().expect("why");
    assert!(
        said.ends_with("Open the thread and press the button there"),
        "{said}"
    );
    w.keys("b 1");
    let there = Got {
        thread: Some(THREAD),
        ..got("yes", &[], "Clicked “Yes”")
    };
    assert_eq!(w.asked().sent, [there.clone(), there]);
}

/// A timeline that is built anew gives its rows other keys: an open form and a
/// press under way follow their message.
#[gpui::test]
fn a_form_and_a_press_follow_their_message(cx: &mut TestAppContext) {
    let two = json!([asks(), button("Yes", &command("yes"))]);
    let mut w = Window::new(cx, &two);
    w.asked().held = true;
    w.keys("b 2 b 1 alt-down tab tab");
    w.typed("snow");
    w.ws.update(w.cx, |ws, _| {
        let carried = std::collections::HashMap::from([(5, 9)]);
        ws.buttons.carry(0, ROOM, &carried);
    });
    let value = message(9, &two);
    let source = message(5, &two).source;
    feed(
        &w.ws,
        w.cx,
        vec![VectorDiff::Set {
            index: 0,
            value: TimelineRow { source, ..value },
        }],
    );
    w.settle();
    w.keys("enter");
    assert!(!w.form_open());
    assert_eq!(w.asked().sent.last().map(|sent| sent.row), Some(RowKey(9)));
    w.select(9);
    w.keys("b 2");
    let waits = "Refused: your last press is still on its way";
    assert_eq!(w.said().as_deref(), Some(waits));
    let first = w.asked().under_way.remove(0);
    first.send(None).expect("it is waited for");
    w.settle();
    w.keys("b 2");
    assert_eq!(w.asked().sent.len(), 3);
}

/// A text of many lines leaves its answers in reach of the pointer, in a
/// thread's narrow panel too.
#[gpui::test]
fn a_long_text_leaves_its_answers_in_reach(cx: &mut TestAppContext) {
    let long = json!([button(
        "Code",
        &json!({ "type": "copy", "text": "a\n".repeat(900) })
    )]);
    let mut w = Window::new(cx, &long);
    w.in_thread(&long);
    w.keys("b 1");
    assert!(w.question());
    let answers = |w: &mut Window<'_>| {
        w.cx.update(|window, cx| {
            let drawn = crate::a11y::Pressables::drawn(window, cx);
            drawn.iter().any(|d| d.id.ends_with(".link.cancel"))
        })
    };
    assert!(!answers(&mut w), "the text is taller than the panel");
    // The composer stays in sight below it.
    let composer = drawn(w.cx, "kyubi.panel.thread.", ".composer");
    w.cx.simulate_event(ScrollEvent {
        position: composer - point(px(0.), px(100.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(-100_000.))),
        ..ScrollEvent::default()
    });
    w.settle();
    assert!(answers(&mut w));
    w.click(".link.cancel");
    assert!(!w.question());
}

/// The hints behind `b` name the buttons that are there and no others, and
/// say no user ID.
#[gpui::test]
fn the_hints_name_the_buttons(cx: &mut TestAppContext) {
    let sign = json!({ "id": "sign", "icon": { "emoji": "@carol:hs.test" } });
    let mut w = Window::new(cx, &json!([asks(), button("No", &command("no")), sign]));
    let hints = |w: &mut Window<'_>| {
        w.keys("b");
        w.cx.executor()
            .advance_clock(std::time::Duration::from_millis(400));
        w.settle();
        let hints =
            w.cx.update(|_, cx| w.ws.read(cx).which_key.read(cx).hints());
        w.keys("escape");
        hints.expect("they are shown")
    };
    let shown = hints(&mut w);
    let named: Vec<_> = shown.iter().map(|(key, name)| (&**key, &**name)).collect();
    assert_eq!(named[..2], [("1", "Paint"), ("2", "No")]);
    assert_eq!(named.len(), 3);
    w.edited(&json!([]));
    let shown = hints(&mut w);
    let one = ("1".to_owned(), "Press a button of the message".to_owned());
    assert_eq!(shown, [one]);
}

/// A button's picture is asked for by the key that the row has it under, only
/// while its button is drawn; until it is there its place is kept, and one
/// that may not load or fails has the sign (D923).
#[gpui::test]
fn a_picture_loads_with_its_button(cx: &mut TestAppContext) {
    let pictured = |label: &str, uri: &str| {
        let mut button = button(label, &command("go"));
        button["icon"] = json!({ "url": uri, "info": { "w": 90, "h": 30 } });
        button
    };
    let mut window = Window::new(cx, &json!([]));
    let list = json!([
        pictured("Known", "mxc://example.org/a"),
        pictured("Unknown", "mxc://example.org/b"),
    ]);
    let mut value = message(5, &list);
    let source = value.source.as_mut().and_then(Arc::get_mut);
    source.expect("its own").emoji = Arc::from([RowEmoji {
        uri: "mxc://example.org/a".into(),
        preview: PreviewKey(1),
    }]);
    window.switch(false);
    feed(
        &window.ws,
        window.cx,
        vec![VectorDiff::Set { index: 0, value }],
    );
    window.settle();
    assert_eq!(window.asked().pictures, [], "no button is drawn");
    window.switch(true);
    assert_eq!(window.asked().pictures, [PreviewKey(1)]);
    let p = window
        .ws
        .update(window.cx, |ws, _| ws.layout.focused_panel().raw());
    let part = |window: &mut Window<'_>, end: &str| {
        let id = format!("kyubi.panel.timeline.{p}.row.5.button.{end}");
        window.cx.debug_bounds(id.leak())
    };
    let picture = |window: &mut Window<'_>, nth: u64| {
        let picture = part(window, &format!("{nth}.picture"))?;
        Some((picture.size.width / picture.size.height).round())
    };
    let before = part(&mut window, "1").expect("the button");
    assert_eq!(picture(&mut window, 1), None, "not there yet");
    let comes = |window: &mut Window<'_>, answer| {
        window.ws.update(window.cx, |ws, cx| {
            let event = AccountEvent::Preview {
                preview: PreviewKey(1),
                room: ROOM,
                answer,
            };
            ws.account_event(0, event, cx);
            cx.notify();
        });
        window.settle();
    };
    let pixels = PreviewPixels {
        width: 4,
        height: 4,
        rgba: vec![200; 64],
    };
    for none in [PreviewAnswer::Held, PreviewAnswer::Failed] {
        comes(&mut window, none);
        assert_eq!(picture(&mut window, 1), None);
    }
    comes(&mut window, PreviewAnswer::Loaded(pixels));
    assert_eq!(picture(&mut window, 1), Some(3.), "as wide as stated");
    assert_eq!(picture(&mut window, 2), None);
    assert_eq!(part(&mut window, "1"), Some(before), "nothing moved");
    assert!(!window.tree().contains("mxc://"));
}
