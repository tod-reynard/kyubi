// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what marks a bot (D922, `bot_marks.rs`, `typing.rs`): who
//! gets the tag "Bot" beside the name, on what evidence, and what the line
//! of those who type says of them.

use std::sync::Arc;

use eyeball_im::VectorDiff;
use gpui::{Bounds, Pixels, TestAppContext};
use kyubi_matrix::account::actor::{AccountEvent, AccountState};
use kyubi_matrix::account::bots::{Listing, RoomCommands};
use kyubi_matrix::account::members::{Membership, Power, Role};
use kyubi_matrix::account::rows::{RoomKey, TimelineRow, UserKey};
use kyubi_matrix::account::threads::{ThreadEvent, ThreadKey};
use serde_json::json;

use super::super::members::actions as members;
use super::super::people::tests::person;
use super::bot_buttons::{BOT, ROOM, Window, button, command, message};
use super::bot_commands::{GATE, commands};
use super::members::{deliver, member};
use super::rich::html_row;

const PERSON: UserKey = UserKey(12);

/// A message of `sender` without buttons.
fn plain(key: u64, sender: UserKey, name: &str) -> TimelineRow {
    let mut row = html_row(key, "Hello", "Hello");
    row.sender = Some(sender);
    row.sender_name = name.to_owned();
    row.sender_id = Some(format!("@{}:example.org", name.to_lowercase()));
    row.time = Some(1_766_000_000_000);
    row
}

impl Window<'_> {
    fn event(&mut self, event: AccountEvent) {
        self.ws
            .update(self.cx, |ws, cx| ws.account_event(0, event, cx));
        self.settle();
    }

    /// The room's timeline becomes `rows`.
    fn rows(&mut self, rows: Vec<TimelineRow>) {
        self.event(AccountEvent::Timeline {
            room: ROOM,
            diffs: vec![VectorDiff::Reset {
                values: rows.into_iter().collect(),
            }],
            carried: Vec::new(),
        });
    }

    /// Where `what` of message `key` is drawn in the focused panel.
    fn part(&mut self, key: u64, what: &str) -> Option<Bounds<Pixels>> {
        let ws = &self.ws;
        let panel = self
            .cx
            .update(|_, cx| ws.read(cx).layout.focused_panel().raw());
        self.cx
            .debug_bounds(format!("row-{panel}-{key}-{what}").leak())
    }
}

/// Who wrote a message with buttons has the tag on all their messages, right
/// after the name, and the row says it; nobody else has, and with the switch
/// off nobody has.
#[gpui::test]
fn who_writes_buttons_has_the_tag(cx: &mut TestAppContext) {
    let buttons = json!([button("Go", &command("go"))]);
    let mut window = Window::new(cx, &buttons);
    let rows = || {
        vec![
            plain(1, BOT, "Fox"),
            plain(2, PERSON, "Ann"),
            message(3, &buttons),
        ]
    };
    window.rows(rows());
    for width in [1600., 420.] {
        window
            .cx
            .simulate_resize(gpui::size(gpui::px(width), gpui::px(900.)));
        window.settle();
        for key in [1, 3] {
            let tag = window.part(key, "bot").expect("a bot's");
            let name = window.part(key, "sender").expect("a sender");
            let time = window.part(key, "time");
            assert_eq!(time.is_some(), key == 1);
            assert!(tag.left() >= name.right(), "{width}: {tag:?} {name:?}");
            assert!(tag.left() - name.right() < gpui::px(12.), "{width}");
            assert!(
                time.is_none_or(|time| tag.right() <= time.left()),
                "{width}"
            );
        }
        assert_eq!(window.part(2, "bot"), None);
    }
    assert_eq!(window.tree().matches(", from a bot").count(), 2);
    window.switch(false);
    assert_eq!(window.part(1, "bot"), None);
    assert!(!window.tree().contains("from a bot"));
}

/// What was seen stays known: an answer that takes the buttons away leaves
/// the tag. It is known in the room where it was seen alone.
#[gpui::test]
fn a_bot_stays_one_in_its_room(cx: &mut TestAppContext) {
    let buttons = json!([button("Go", &command("go"))]);
    let mut window = Window::new(cx, &buttons);
    window.rows(vec![message(1, &buttons)]);
    window.rows(vec![plain(1, BOT, "Fox")]);
    assert!(window.part(1, "bot").is_some());
    window.ws.update(window.cx, |ws, _| {
        assert!(ws.is_bot(0, ROOM, BOT));
        assert!(!ws.is_bot(0, RoomKey(2), BOT));
        ws.bots.forget_account(0);
        assert!(!ws.is_bot(0, ROOM, BOT));
    });
}

/// Buttons in a thread are evidence too, in the thread and in its room.
#[gpui::test]
fn a_thread_shows_who_is_a_bot(cx: &mut TestAppContext) {
    let buttons = json!([button("Go", &command("go"))]);
    let mut window = Window::new(cx, &json!([]));
    window.rows(vec![plain(1, BOT, "Fox")]);
    assert_eq!(window.part(1, "bot"), None);
    window.ws.update_in(window.cx, |ws, window, cx| {
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, ROOM, ThreadKey(7), window, cx);
    });
    window.settle();
    window.event(AccountEvent::Threads(ThreadEvent::Timeline {
        room: ROOM,
        thread: ThreadKey(7),
        diffs: vec![VectorDiff::PushBack {
            value: message(5, &buttons),
        }],
    }));
    assert!(window.part(5, "bot").is_some(), "in the thread");
    assert!(window.tree().contains(", from a bot"));
    window.ws.update(window.cx, |ws, _| {
        assert!(ws.is_bot(0, ROOM, BOT), "in the room");
    });
}

/// A bot that types prepares a reply, and people type, in one line.
#[gpui::test]
fn a_bot_prepares_a_reply(cx: &mut TestAppContext) {
    let buttons = json!([button("Go", &command("go"))]);
    let mut window = Window::new(cx, &buttons);
    window.event(AccountEvent::State(AccountState::Syncing));
    window.rows(vec![message(1, &buttons)]);
    let fox = person(BOT.0, Some("Fox"), "@fox:example.org");
    let ann = person(PERSON.0, Some("Ann"), "@ann:example.org");
    let typing = |people| AccountEvent::Typing { room: ROOM, people };
    window.event(typing(vec![fox.clone()]));
    assert!(window.tree().contains("Fox is preparing a reply…"));
    window.event(typing(vec![fox, ann]));
    let tree = window.tree();
    assert!(tree.contains("Ann is typing… Fox is preparing a reply…"));
    window.switch(false);
    assert!(window.tree().contains("Fox and Ann are typing…"));
}

/// Whoever describes commands is a bot too: at the head of a message and in
/// the list of members, which says it.
#[gpui::test]
fn who_describes_commands_has_the_tag(cx: &mut TestAppContext) {
    let ann = UserKey(99);
    let mut window = Window::new(cx, &json!([]));
    window.rows(vec![plain(1, GATE, "Gatekeeper"), plain(2, ann, "Ann")]);
    assert_eq!(window.part(1, "bot"), None, "nothing is known yet");
    window.event(AccountEvent::BotCommands {
        room: ROOM,
        commands: Arc::new(RoomCommands::from(commands())),
        listing: Listing::Whole,
    });
    assert!(window.part(1, "bot").is_some());
    assert_eq!(window.part(2, "bot"), None);
    window.cx.dispatch_action(members::OpenMembers);
    window.settle();
    let joined = |user: UserKey, name| {
        let power = Power::Level(0);
        member(user.0, Some(name), Membership::Joined, power, Role::User)
    };
    let list = vec![joined(GATE, "Gatekeeper"), joined(ann, "Ann")];
    deliver(&window.ws, window.cx, list);
    window.settle();
    let tree = window.tree();
    assert!(tree.contains("Gatekeeper, user, bot"), "{tree}");
    assert!(!tree.contains("Ann, user, bot"), "{tree}");
}
