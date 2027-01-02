// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of reactions to a thread's messages (`thread_reactions.rs`,
//! D614): the mouse and the keys react to a message in a thread panel as in
//! the room's timeline, the reaction names the thread it is of, and the
//! panel asks before one goes out where the room's would.

use std::sync::{Arc, Mutex, PoisonError};

use eyeball_im::VectorDiff;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px};
use kyubi_core::layout::{OpenKind, PanelId};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, SendError};
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::rows::{
    FileKind, Person, Reaction, RoomKey, RowContent, RowKey, RowPool, Shield, TimelineRow, UserKey,
};
use kyubi_matrix::account::threads::{ThreadEvent, ThreadKey};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::KeymapPreset;
use tokio::sync::oneshot;

use super::super::Workspace;
use super::super::send_as::{PANEL_GONE, SEND_WAITS};
use super::super::threads::actions::SelectRow;
use super::media::file_row;
use super::{click, message_row, workspace_in};
use crate::accounts::send_as;
use crate::actions::panel;
use crate::snapshot::ModelSnap;

const ROOM: RoomKey = RoomKey(1);
const THREAD: ThreadKey = ThreadKey(7);
const THUMB: &str = "\u{1f44d}";

/// A reaction as an actor was sent it: the thread, the message, the key,
/// whether its account was confirmed, and whether the message another
/// account's keys decrypted was.
type Sent = (Option<u64>, u64, String, bool, bool);

/// What waits for the test's answer.
type Held = Arc<Mutex<Vec<oneshot::Sender<Result<(), SendError>>>>>;

/// How a fake actor answers a reaction.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// It is sent.
    Sent,
    /// Its account is asked about first (`writing.composer.confirm_send`).
    Asks,
    /// Not until the test does.
    Later,
}

struct Reacting {
    acct: AcctId,
    answer: Answer,
    sent: Arc<Mutex<Vec<Sent>>>,
    held: Held,
}

impl AccountHandle for Reacting {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let Command::React {
            send_as,
            thread,
            row,
            key,
            confirmed,
            done,
            ..
        } = command
        else {
            return Ok(());
        };
        let sure = send_as.confirmed_for == Some(self.acct);
        let mut sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
        sent.push((thread.map(|t| t.0), row.0, key, sure, confirmed));
        let answer = match self.answer {
            Answer::Later => {
                let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
                held.push(done);
                return Ok(());
            }
            Answer::Asks if !sure => Err(SendError::ConfirmSend),
            _ => Ok(()),
        };
        let _answered = done.send(answer);
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

struct Thread<'a> {
    ws: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    panel: PanelId,
    sent: Arc<Mutex<Vec<Sent>>>,
    held: Held,
}

/// Thread 7 of room 1 in a focused panel of its own, with `rows`, for an
/// account that answers with `answer`; a second account stands by.
fn thread(cx: &mut TestAppContext, answer: Answer, rows: Vec<TimelineRow>) -> Thread<'_> {
    let (sent, held) = (Arc::default(), Arc::default());
    let account = || -> Arc<dyn AccountHandle> {
        Arc::new(Reacting {
            acct: AcctId::new_random(),
            answer,
            sent: Arc::clone(&sent),
            held: Arc::clone(&held),
        })
    };
    let handles = vec![account(), account()];
    let (ws, cx) = workspace_in(cx, handles, KeymapPreset::Kyubi);
    let panel = ws.update_in(cx, |ws, window, cx| {
        ws.open_room(0, ROOM, OpenKind::Target, window, cx);
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, ROOM, THREAD, window, cx);
        ws.layout.focused_panel()
    });
    let mut thread = Thread {
        ws,
        cx,
        panel,
        sent,
        held,
    };
    thread.rows(rows);
    thread
}

impl Thread<'_> {
    fn settle(&mut self) {
        for _ in 0..2 {
            self.cx.run_until_parked();
            self.cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        self.cx.run_until_parked();
    }

    /// Has the thread hold `rows`.
    fn rows(&mut self, rows: Vec<TimelineRow>) {
        self.ws.update(self.cx, |ws, cx| {
            let values = rows.into_iter().collect();
            let event = ThreadEvent::Timeline {
                room: ROOM,
                thread: THREAD,
                diffs: vec![VectorDiff::Reset { values }],
            };
            ws.threads.apply(0, event);
            ws.data_revision += 1;
            cx.notify();
        });
        self.settle();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.settle();
    }

    fn select(&mut self, row: u64) {
        self.cx.dispatch_action(SelectRow { row });
        self.settle();
    }

    fn selected(&mut self) -> Option<u64> {
        let panel = self.panel;
        self.cx.update(|_, cx| {
            let ws = self.ws.read(cx);
            match ws.panel_model(panel, cx) {
                Some(ModelSnap::Thread { selected, .. }) => selected,
                _ => None,
            }
        })
    }

    /// Presses the part of message `row` called `part`.
    fn press(&mut self, row: u64, part: &str) {
        let id = format!("kyubi.panel.thread.{}.row.{row}.{part}", self.panel.raw());
        click(self.cx, &id);
        self.settle();
    }

    /// The parts of message `row` that take a press.
    fn parts(&mut self, row: u64) -> Vec<String> {
        let start = format!("kyubi.panel.thread.{}.row.{row}.", self.panel.raw());
        self.cx.update(|window, cx| {
            let drawn = crate::a11y::Pressables::drawn(window, cx);
            let parts = drawn.iter().filter_map(|d| d.id.strip_prefix(&start));
            parts.map(str::to_owned).collect()
        })
    }

    fn drawn(&mut self, selector: String) -> bool {
        self.cx.debug_bounds(selector.leak()).is_some()
    }

    fn point_at(&mut self, row: u64) {
        let id = format!("thread-row-{}-{row}-frame", self.panel.raw());
        let at = self.cx.debug_bounds(id.leak()).expect("the row is drawn");
        self.cx
            .simulate_mouse_move(at.center(), None, Modifiers::default());
        self.settle();
    }

    /// What was sent since this was last asked.
    fn sent(&self) -> Vec<Sent> {
        let mut sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut sent)
    }

    fn status(&mut self) -> Option<String> {
        let ws = &self.ws;
        self.cx
            .update(|_, cx| ws.read(cx).status.as_ref().map(ToString::to_string))
    }

    /// The name and the text of what the panel asks.
    fn asks(&mut self) -> Option<(String, String)> {
        let panel = self.panel;
        let ws = &self.ws;
        self.cx
            .update(|_, cx| match ws.read(cx).panel_model(panel, cx) {
                Some(ModelSnap::Thread {
                    send_as: Some(asks),
                    ..
                }) => Some((asks.send.to_owned(), asks.text)),
                _ => None,
            })
    }
}

/// `key` to message `row` of the thread, unconfirmed.
fn plain(row: u64, key: &str) -> Vec<Sent> {
    vec![(Some(THREAD.0), row, key.to_owned(), false, false)]
}

/// Message `key` with a thumb by Mika and by the account as Kai.
fn reacted_row(key: u64) -> TimelineRow {
    let mut row = message_row(key, false);
    row.reactions = vec![Reaction {
        key: THUMB.to_owned(),
        count: 2,
        own: true,
        people: [(1, "Mika", "@mika"), (2, "Kai", "@kai")]
            .map(|(n, name, local)| Person {
                user: UserKey(n),
                name: name.to_owned(),
                id: Some(format!("{local}:example.org")),
                face: Face::default(),
            })
            .to_vec(),
        image: None,
    }];
    row
}

/// A press on a reaction takes it back or joins it, and the message pointed
/// at has the button that picks one to add, whether or not it is selected.
#[gpui::test]
fn the_mouse_reacts_in_a_thread(cx: &mut TestAppContext) {
    let picture = file_row(3, "fox.png", FileKind::Image);
    let rows = vec![message_row(1, false), reacted_row(2), picture];
    let mut t = thread(cx, Answer::Sent, rows);
    t.press(2, "reaction.1");
    assert_eq!(t.sent(), plain(2, THUMB));
    assert_eq!(t.selected(), Some(2));

    t.point_at(1);
    let buttons = ["reply", "react", "source"];
    assert_eq!(t.parts(1), buttons, "as in the room (D1436)");
    assert_eq!(t.selected(), Some(2), "pointing selects nothing");
    t.press(1, "react");
    assert_eq!(t.sent(), [], "the button sends nothing by itself");
    assert_eq!(t.parts(1), buttons, "they stay while the picker is open");
    t.keys("s q u i d enter");
    assert_eq!(t.sent(), plain(1, "\u{1f991}"));
    assert_eq!(t.selected(), Some(1));
    t.point_at(3);
    let parts = t.parts(3);
    assert!(parts.iter().any(|part| part == "save"), "{parts:?}");
    let away = point(px(1.), px(1.));
    t.cx.simulate_mouse_move(away, None, Modifiers::default());
    t.settle();
    assert!(!t.parts(3).iter().any(|part| part == "react"));
    assert_eq!(t.asks(), None);
}

/// The keys that react in the room's timeline do in a thread: the quick
/// ones, a reaction by its place, and any emoji from the picker.
#[gpui::test]
fn the_keys_react_in_a_thread(cx: &mut TestAppContext) {
    let mut t = thread(
        cx,
        Answer::Sent,
        vec![message_row(1, false), reacted_row(2)],
    );
    t.select(2);
    t.keys("1");
    assert_eq!(t.sent(), plain(2, THUMB));
    t.keys("2");
    assert_eq!(t.sent(), []);
    assert!(t.status().is_some_and(|s| s.contains("no reaction at")));
    t.select(1);
    t.keys("h");
    assert_eq!(t.sent(), plain(1, "\u{2764}\u{fe0f}"));
    t.keys("+");
    assert!(t.drawn("emoji-picker".to_owned()));
    t.keys("s q u i d enter");
    assert!(!t.drawn("emoji-picker".to_owned()));
    assert_eq!(t.sent(), plain(1, "\u{1f991}"));
}

/// `g +` shows who reacted to a thread's message, by name, until `escape`,
/// and the card follows the selection.
#[gpui::test]
fn the_keys_show_who_reacted_in_a_thread(cx: &mut TestAppContext) {
    let mut t = thread(
        cx,
        Answer::Sent,
        vec![message_row(1, false), reacted_row(2)],
    );
    let card = format!("kyubi.panel.thread.{}.reacted", t.panel.raw());
    let entry = format!("reacted-{}-0", t.panel.raw());
    t.select(1);
    t.keys("g +");
    assert!(!t.drawn(card.clone()), "nobody has");
    t.select(2);
    let _before = crate::emoji::drawn::take();
    t.keys("g +");
    assert!(t.drawn(card.clone()) && t.drawn(entry.clone()));
    let drawn = crate::emoji::drawn::take();
    let who = "Mika @mika:example.org, Kai @kai:example.org";
    assert!(drawn.contains(who), "{drawn:?}");
    t.select(1);
    assert!(t.drawn(card.clone()) && !t.drawn(entry));
    t.keys("escape");
    assert!(!t.drawn(card));
    assert_eq!(t.selected(), Some(1), "the selection stays");
}

/// `g e` shows the emoji of a thread's message large, until `escape`, and
/// `g +` puts who reacted in its place (D514).
#[gpui::test]
fn the_keys_show_a_threads_emoji(cx: &mut TestAppContext) {
    let mut party = reacted_row(2);
    if let RowContent::Message { body, .. } = &mut party.content {
        *body = "well done \u{1f389}".into();
    }
    let mut t = thread(cx, Answer::Sent, vec![message_row(1, false), party]);
    let panel = t.panel.raw();
    let card = |of: &str| format!("kyubi.panel.thread.{panel}.{of}");
    let entry = format!("large-{panel}-0");
    t.select(1);
    t.keys("g e");
    assert!(!t.drawn(card("emoji")), "it has none");
    t.select(2);
    t.keys("g e");
    assert!(t.drawn(card("emoji")) && t.drawn(entry.clone()));
    t.keys("g +");
    assert!(t.drawn(card("reacted")) && !t.drawn(card("emoji")));
    t.keys("g e");
    assert!(t.drawn(entry) && !t.drawn(card("reacted")));
    t.keys("escape");
    assert!(!t.drawn(card("emoji")));
    assert_eq!(t.selected(), Some(2), "the selection stays");
}

/// Where `writing.composer.confirm_send` asks which account sends, the panel does,
/// and the reaction goes out once the user says so. What comes meanwhile is
/// refused, and what is cancelled is not sent.
#[gpui::test]
fn a_threads_reaction_waits_for_its_account(cx: &mut TestAppContext) {
    let mut t = thread(
        cx,
        Answer::Asks,
        vec![message_row(1, false), reacted_row(2)],
    );
    t.press(2, "reaction.1");
    assert_eq!(t.sent(), plain(2, THUMB));
    let (what, text) = t.asks().expect("it asks");
    assert_eq!(what, "react");
    assert!(text.contains("Account 1"), "{text}");
    t.press(2, "reaction.1");
    assert_eq!(t.sent(), plain(2, THUMB));
    assert_eq!(t.status().as_deref(), Some(SEND_WAITS));
    t.cx.dispatch_action(send_as::Confirm);
    t.settle();
    assert_eq!(t.asks(), None);
    let sure = (Some(THREAD.0), 2, THUMB.to_owned(), true, false);
    assert_eq!(t.sent(), [sure]);

    t.press(2, "reaction.1");
    assert_eq!(t.sent().len(), 1);
    t.cx.dispatch_action(send_as::Cancel);
    t.settle();
    assert_eq!((t.asks(), t.sent()), (None, vec![]));
}

/// A reaction to a message that another account's keys decrypted shows that
/// the sender's room is read by both, so the panel names both and asks
/// before anything goes out (KS-24, D46). The account is asked about after.
#[gpui::test]
fn a_reaction_to_a_threads_pooled_message_asks_first(cx: &mut TestAppContext) {
    let mut t = thread(cx, Answer::Asks, Vec::new());
    let by = t.ws.read_with(t.cx, |ws, _| ws.accounts[1].acct);
    let mut row = reacted_row(2);
    row.pool = Some(RowPool::Shown {
        by,
        room: ROOM,
        shield: Shield::None,
    });
    t.rows(vec![row]);
    t.press(2, "reaction.1");
    assert_eq!(t.sent(), [], "nothing before the answer");
    let (what, text) = t.asks().expect("it asks");
    assert_eq!(what, "react");
    assert!(
        text.contains("Account 1") && text.contains("Account 2"),
        "{text}"
    );
    t.cx.dispatch_action(send_as::Confirm);
    t.settle();
    let (_, second) = t.asks().expect("which account, next");
    assert_ne!(text, second);
    t.cx.dispatch_action(send_as::Confirm);
    t.settle();
    let once = |sure| (Some(THREAD.0), 2, THUMB.to_owned(), sure, true);
    assert_eq!(t.sent(), [once(false), once(true)]);
    assert_eq!(t.asks(), None);
}

/// A question that comes back once the panel has closed asks nothing
/// elsewhere, and says that the reaction was not sent.
#[gpui::test]
fn a_late_question_finds_its_panel_gone(cx: &mut TestAppContext) {
    let mut t = thread(cx, Answer::Later, vec![reacted_row(2)]);
    t.press(2, "reaction.1");
    t.cx.dispatch_action(panel::Close {
        panel: t.panel.raw(),
    });
    t.settle();
    let mut held = t.held.lock().unwrap_or_else(PoisonError::into_inner);
    let done = held.pop().expect("the reaction was sent");
    drop(held);
    let _answered = done.send(Err(SendError::ConfirmSend));
    t.settle();
    assert_eq!(t.asks(), None);
    assert_eq!(t.status().as_deref(), Some(PANEL_GONE));
}

/// The viewer reacts to a thread's picture as to a room's, and closes for
/// the panel's question.
#[gpui::test]
fn the_viewer_reacts_in_a_thread(cx: &mut TestAppContext) {
    let picture = || vec![file_row(3, "fox.png", FileKind::Image)];
    let viewed = |t: &mut Thread<'_>| t.drawn("media-viewer-stage".to_owned());
    let mut t = thread(cx, Answer::Sent, picture());
    t.select(3);
    t.keys("o");
    assert!(viewed(&mut t));
    t.keys("l");
    assert_eq!(t.sent(), plain(3, THUMB));
    assert!(viewed(&mut t), "it stays open");

    let by = t.ws.read_with(t.cx, |ws, _| ws.accounts[1].acct);
    let mut rows = picture();
    rows[0].pool = Some(RowPool::Shown {
        by,
        room: ROOM,
        shield: Shield::None,
    });
    t.rows(rows);
    t.keys("l");
    assert_eq!(t.sent(), []);
    assert!(!viewed(&mut t), "the question can be seen");
    assert!(t.asks().is_some());
    t.keys("enter");
    let sent = (Some(THREAD.0), 3, THUMB.to_owned(), false, true);
    assert_eq!(t.sent(), [sent]);
    let row = t.selected().map(RowKey);
    assert_eq!(row, Some(RowKey(3)));
}

/// B615: a press selects its message and then acts on the selected one. On a
/// message that has just gone it does nothing to the one selected before.
#[gpui::test]
fn a_press_on_a_message_that_went_reacts_to_none(cx: &mut TestAppContext) {
    let mut t = thread(cx, Answer::Sent, vec![reacted_row(1), reacted_row(2)]);
    t.select(1);
    t.rows(vec![reacted_row(1)]);
    // The press on the last frame that showed the message.
    t.cx.dispatch_action(SelectRow { row: 2 });
    t.cx.dispatch_action(crate::accounts::React {
        key: THUMB.to_owned(),
    });
    t.settle();
    assert_eq!(t.sent(), []);
    assert_eq!(t.selected(), None);
}
