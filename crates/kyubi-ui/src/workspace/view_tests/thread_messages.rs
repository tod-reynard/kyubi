// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of acting on the messages of a thread as on those of a room
//! (D1436 to D1438): the same buttons, menu and keys but for what a thread
//! has nothing for, a reply that answers one message of the thread, by mouse
//! alone and by keys alone, and several messages selected there.

use std::sync::{Arc, Mutex, PoisonError};

use eyeball_im::VectorDiff;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use kyubi_core::layout::{OpenKind, PanelId};
use kyubi_feature_api::host::HostRequest;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, SendError};
use kyubi_matrix::account::edits::RedactRights;
use kyubi_matrix::account::links::LinkCommand;
use kyubi_matrix::account::pins::{PinChange, PinCommand};
use kyubi_matrix::account::reporting::Subject;
use kyubi_matrix::account::rows::{RoomKey, RowPool, Shield, TimelineRow, UserKey};
use kyubi_matrix::account::threads::{ListUpdate, Paging, ThreadCommand, ThreadEvent, ThreadKey};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::KeymapPreset;

use super::super::Workspace;
use super::super::context_menu_tests::{bounds, click, drawn, entries, pick, right_click};
use super::rich::html_row;
use super::threads::entry;
use super::{feed, workspace_in};
use crate::a11y::Pressables;
use crate::accounts::{composer, pooled_row, send_as};
use crate::snapshot::ModelSnap;

const ROOM: RoomKey = RoomKey(1);
const THREAD: ThreadKey = ThreadKey(7);

/// What the account was asked to do, one line each.
type Asked = Arc<Mutex<Vec<String>>>;

/// An account that does all it is asked, once the user has confirmed the
/// answer to a message that another account's keys decrypted.
struct Doing {
    acct: AcctId,
    asked: Asked,
    /// The messages of that kind; [`ROOT`] for the thread's root.
    pooled: Arc<Mutex<Vec<u64>>>,
}

/// Stands for the thread's root among the pooled messages.
const ROOT: u64 = 0;

impl AccountHandle for Doing {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let said = match command {
            Command::SendReply {
                thread,
                row,
                body,
                notify,
                confirmed,
                done,
                ..
            } => {
                let pooled = self.pooled.lock().unwrap_or_else(PoisonError::into_inner);
                let asks = pooled.contains(&row.0) && !confirmed;
                let sure_of_root = thread.is_some_and(|to| to.confirmed);
                let asks_root = pooled.contains(&ROOT) && !sure_of_root;
                let _answered = done.send(if asks {
                    Err(SendError::NeedsConfirmation)
                } else if asks_root {
                    Err(SendError::RootNeedsConfirmation)
                } else {
                    Ok(())
                });
                let place = thread.map_or_else(
                    || "the room".to_owned(),
                    |to| format!("thread {}", to.thread.0),
                );
                let bell = if notify { "" } else { ", silent" };
                let sure = match (confirmed, sure_of_root) {
                    (false, false) => "",
                    (true, false) => ", confirmed",
                    (false, true) => ", root confirmed",
                    (true, true) => ", both confirmed",
                };
                format!("reply to {} in {place}: {}{bell}{sure}", row.0, body.text)
            }
            Command::Threads(ThreadCommand::Send {
                thread, body, done, ..
            }) => {
                let _answered = done.send(Ok(()));
                format!("write in thread {}: {}", thread.0, body.text)
            }
            Command::Pins(PinCommand::Pin { rows, done, .. }) => {
                let _answered = done.send(Ok(PinChange::Changed));
                format!("pin {:?}", rows.iter().map(|row| row.0).collect::<Vec<_>>())
            }
            Command::Report(report) => match report.subject {
                Subject::Event(row) => format!("report {}: {}", row.0, report.reason),
                other => format!("report {}", other.name()),
            },
            Command::Links(LinkCommand::Permalink { row, .. }) => format!("link to {}", row.0),
            _ => return Ok(()),
        };
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.push(said);
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// Where the messages are shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum In {
    Room,
    Thread,
}

struct Shown<'a> {
    ws: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    place: In,
    panel: PanelId,
    asked: Asked,
    pooled: Arc<Mutex<Vec<u64>>>,
}

/// Message `key` of another person, which reads "text `key`".
fn text(key: u64) -> TimelineRow {
    let body = format!("text {key}");
    let mut row = html_row(key, &body, &format!("<p>{body}</p>"));
    row.sender = Some(UserKey(9));
    row.sender_id = Some("@carol:example.org".into());
    row
}

/// `rows` in a focused panel of room 1, or of a thread of it, with the keys
/// of `preset`; a second account stands by.
fn shown(
    cx: &mut TestAppContext,
    place: In,
    preset: KeymapPreset,
    rows: Vec<TimelineRow>,
) -> Shown<'_> {
    super::super::rich_rows::forget_prepared();
    let (asked, pooled) = (Asked::default(), Arc::<Mutex<Vec<u64>>>::default());
    let account = || -> Arc<dyn AccountHandle> {
        Arc::new(Doing {
            acct: AcctId::new_random(),
            asked: Arc::clone(&asked),
            pooled: Arc::clone(&pooled),
        })
    };
    let handles = vec![account(), account()];
    let (ws, cx) = workspace_in(cx, handles, preset);
    let panel = ws.update_in(cx, |ws, window, cx| {
        ws.open_room(0, ROOM, OpenKind::Target, window, cx);
        if place == In::Thread {
            let from = ws.layout.focused_panel();
            ws.open_thread(from, 0, ROOM, THREAD, window, cx);
        }
        ws.layout.focused_panel()
    });
    let mut shown = Shown {
        ws,
        cx,
        place,
        panel,
        asked,
        pooled,
    };
    shown.hold(rows);
    shown
}

impl Shown<'_> {
    fn settle(&mut self) {
        for _ in 0..2 {
            self.cx.run_until_parked();
            self.cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        self.cx.run_until_parked();
    }

    /// Has the room or the thread hold `rows`.
    fn hold(&mut self, rows: Vec<TimelineRow>) {
        let diffs = vec![VectorDiff::Reset {
            values: rows.into_iter().collect(),
        }];
        if self.place == In::Room {
            feed(&self.ws, self.cx, diffs);
        } else {
            self.ws.update(self.cx, |ws, cx| {
                let event = ThreadEvent::Timeline {
                    room: ROOM,
                    thread: THREAD,
                    diffs,
                };
                ws.thread_event(0, event, cx);
                ws.data_revision += 1;
                cx.notify();
            });
        }
        self.settle();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.settle();
    }

    fn select(&mut self, row: u64) {
        let row = crate::accounts::SelectRow { row };
        self.cx.dispatch_action(row);
        self.settle();
    }

    fn panel_id(&self) -> String {
        let view = match self.place {
            In::Room => "timeline",
            In::Thread => "thread",
        };
        format!("kyubi.panel.{view}.{}", self.panel.raw())
    }

    fn row_id(&self, row: u64) -> String {
        format!("{}.row.{row}", self.panel_id())
    }

    /// The middle of message `row`, clear of its text.
    fn beside(&mut self, row: u64) -> gpui::Point<gpui::Pixels> {
        let id = self.row_id(row);
        let at = self.cx.update(|window, cx| {
            let all = Pressables::drawn(window, cx);
            let row = all.iter().find(|d| d.id == id);
            row.expect("the row is drawn").bounds
        });
        gpui::point(at.left() + at.size.width / 2., at.bottom() - gpui::px(2.))
    }

    /// The buttons of message `row`, with the pointer on it.
    fn buttons(&mut self, row: u64) -> Vec<String> {
        let at = self.beside(row);
        self.cx.simulate_mouse_move(at, None, Modifiers::default());
        self.settle();
        let start = format!("{}.", self.row_id(row));
        self.cx.update(|window, cx| {
            let all = Pressables::drawn(window, cx);
            let parts = all.iter().filter_map(|d| d.id.strip_prefix(&start));
            parts.map(str::to_owned).collect()
        })
    }

    fn press(&mut self, id: &str) {
        let at = self.cx.update(|window, cx| {
            let all = Pressables::drawn(window, cx);
            all.iter().find(|d| d.id == id).map(|d| d.bounds.center())
        });
        click(self.cx, at.expect("it is drawn"));
        self.settle();
    }

    /// The entries of the menu of message `row`.
    fn menu(&mut self, row: u64) -> Vec<&'static str> {
        let at = self.beside(row);
        right_click(self.cx, at);
        entries(&self.ws, self.cx)
    }

    fn model(&mut self) -> ModelSnap {
        let (ws, panel) = (&self.ws, self.panel);
        self.cx
            .update(|_, cx| ws.read(cx).panel_model(panel, cx))
            .expect("the panel shows something")
    }

    /// The message that the next one answers.
    fn answers(&mut self) -> Option<u64> {
        match self.model() {
            ModelSnap::Timeline { reply_to, .. } | ModelSnap::Thread { reply_to, .. } => reply_to,
            _ => panic!("the panel shows messages"),
        }
    }

    /// The selected messages with a tick, and the one the keys are on.
    fn ticked(&mut self) -> (Vec<u64>, Option<u64>) {
        match self.model() {
            ModelSnap::Timeline { rows, selected, .. }
            | ModelSnap::Thread { rows, selected, .. } => {
                let ticked = rows.iter().filter(|row| row.ticked);
                (ticked.map(|row| row.key).collect(), selected)
            }
            _ => panic!("the panel shows messages"),
        }
    }

    /// What was asked of the account since this was last read.
    fn asked(&mut self) -> Vec<String> {
        self.settle();
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut asked)
    }

    fn status(&mut self) -> Option<String> {
        let ws = &self.ws;
        self.cx
            .update(|_, cx| ws.read(cx).status.as_ref().map(ToString::to_string))
    }

    fn clipboard(&mut self) -> Option<String> {
        self.cx.read_from_clipboard()?.text()
    }
}

/// What a room's message has and a thread's has not: a thread has no thread
/// of its own.
const ROOM_ONLY: [&str; 1] = ["thread"];

/// A message has the same buttons and the same menu in a thread as in its
/// room, but for [`ROOM_ONLY`]: one kept out of a thread without being
/// named there fails here (B1840).
#[gpui::test]
fn a_threads_messages_offer_what_a_rooms_do(cx: &mut TestAppContext) {
    let offered = |cx: &mut TestAppContext, place| {
        let mut own = text(2);
        own.own = true;
        let mut read = text(1);
        read.readers = [super::readers::reader(3)].into_iter().collect();
        let mut w = shown(cx, place, KeymapPreset::Kyubi, vec![read, own]);
        let mut all = Vec::new();
        for row in [1, 2] {
            all.push((format!("buttons of {row}"), w.buttons(row)));
            let menu = w.menu(row).into_iter().map(str::to_owned);
            all.push((format!("menu of {row}"), menu.collect()));
            w.keys("escape");
        }
        all
    };
    let in_room = offered(cx, In::Room);
    let in_thread = offered(cx, In::Thread);
    for ((what, room), (_, thread)) in in_room.into_iter().zip(in_thread) {
        assert!(!room.is_empty(), "{what}");
        let room: Vec<String> = room
            .into_iter()
            .filter(|id| !ROOM_ONLY.contains(&id.as_str()))
            .collect();
        assert_eq!(thread, room, "{what}");
    }
}

/// The mouse alone: the button on a thread's message starts a reply to it,
/// which the composer shows, with its cross to drop it, and the message sent
/// names both the thread and the one it answers.
#[gpui::test]
fn the_mouse_replies_in_a_thread(cx: &mut TestAppContext) {
    let rows = vec![text(1), text(2), text(3)];
    let mut w = shown(cx, In::Thread, KeymapPreset::Kyubi, rows);
    w.buttons(2);
    let reply = format!("{}.reply", w.row_id(2));
    w.press(&reply);
    assert_eq!(w.answers(), Some(2));
    w.cx.simulate_input("here");
    w.cx.dispatch_action(composer::Send::default());
    assert_eq!(w.asked(), ["reply to 2 in thread 7: here"]);
    assert_eq!(w.answers(), None, "the next one answers nothing");
    // From the menu, and dropped again.
    let at = w.beside(1);
    right_click(w.cx, at);
    pick(w.cx, "reply");
    w.settle();
    assert_eq!(w.answers(), Some(1));
    w.cx.dispatch_action(composer::CancelReply);
    w.settle();
    assert_eq!(w.answers(), None);
    w.cx.simulate_input("more");
    w.cx.dispatch_action(composer::Send::default());
    assert_eq!(w.asked(), ["write in thread 7: more"]);
}

/// The keys alone: `enter` on the selected message of a thread answers it,
/// as in a room, and Vim's `shift-r`; `i` writes without answering one.
#[gpui::test]
fn the_keys_reply_in_a_thread(cx: &mut TestAppContext) {
    for (preset, reply) in [
        (KeymapPreset::Kyubi, "enter"),
        (KeymapPreset::Vim, "shift-r"),
    ] {
        for (place, named) in [(In::Room, "the room"), (In::Thread, "thread 7")] {
            let mut w = shown(cx, place, preset, vec![text(1), text(2)]);
            w.select(1);
            w.keys(reply);
            assert_eq!(w.answers(), Some(1), "{preset:?} {place:?}");
            w.cx.simulate_input("yes");
            w.cx.dispatch_action(composer::Send::default());
            assert_eq!(w.asked(), [format!("reply to 1 in {named}: yes")]);
        }
    }
    let mut w = shown(cx, In::Thread, KeymapPreset::Kyubi, vec![text(1), text(2)]);
    w.select(2);
    w.keys("i");
    assert_eq!(w.answers(), None);
    w.cx.simulate_input("all");
    w.keys("enter");
    assert_eq!(w.asked(), ["write in thread 7: all"]);
}

/// A reply to a message of the thread that another account's keys decrypted
/// asks first, as one in a room does, in the thread's own panel (KS-24).
#[gpui::test]
fn a_reply_to_a_pooled_message_of_a_thread_asks_first(cx: &mut TestAppContext) {
    let mut w = shown(cx, In::Thread, KeymapPreset::Kyubi, Vec::new());
    let by = w.ws.read_with(w.cx, |ws, _| ws.accounts[1].acct);
    let mut pooled = text(2);
    pooled.pool = Some(RowPool::Shown {
        by,
        room: ROOM,
        shield: Shield::None,
    });
    w.hold(vec![text(1), pooled]);
    w.pooled
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(2);
    w.select(2);
    w.keys("enter");
    let asks = |w: &mut Shown<'_>| match w.model() {
        ModelSnap::Thread { confirm, .. } => confirm.map(|asked| (asked.row, asked.text)),
        _ => panic!("a thread"),
    };
    let (row, question) = asks(&mut w).expect("it asks");
    assert_eq!(row, 2);
    assert!(
        question.contains("Account 1") && question.contains("Account 2"),
        "{question}"
    );
    assert_eq!(w.answers(), None, "nothing before the answer");
    w.keys("escape");
    assert_eq!((asks(&mut w), w.answers()), (None, None));
    w.keys("enter");
    w.cx.dispatch_action(pooled_row::Continue);
    w.settle();
    assert_eq!((asks(&mut w), w.answers()), (None, Some(2)));
    w.cx.simulate_input("ok");
    w.cx.dispatch_action(composer::Send::default());
    assert_eq!(w.asked(), ["reply to 2 in thread 7: ok, confirmed"]);
}

/// A thread whose root another account's keys decrypted asks about the root
/// alone, and a yes to that is none to the message answered (KS-24).
#[gpui::test]
fn a_reply_in_a_pooled_thread_asks_about_its_root(cx: &mut TestAppContext) {
    let mut w = shown(cx, In::Thread, KeymapPreset::Kyubi, vec![text(1), text(2)]);
    w.pooled
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(ROOT);
    w.select(2);
    w.keys("enter");
    w.cx.simulate_input("ok");
    w.cx.dispatch_action(composer::Send::default());
    assert_eq!(w.asked(), ["reply to 2 in thread 7: ok"]);
    assert_eq!(w.answers(), Some(2), "the draft waits with its message");
    w.cx.dispatch_action(send_as::Confirm);
    assert_eq!(w.asked(), ["reply to 2 in thread 7: ok, root confirmed"]);
    assert_eq!(w.answers(), None);
}

/// A draft keeps the message it answers while the panel shows another
/// thread, which has none of it (B1841).
#[gpui::test]
fn a_reply_waits_while_another_thread_is_shown(cx: &mut TestAppContext) {
    let mut w = shown(cx, In::Thread, KeymapPreset::Kyubi, vec![text(1), text(2)]);
    w.select(2);
    w.keys("enter");
    w.cx.simulate_input("later");
    w.settle();
    let first = w.panel.raw();
    let moved = w.ws.update_in(w.cx, |ws, window, cx| {
        for update in [
            ListUpdate::Entries(vec![VectorDiff::Reset {
                values: [entry(7, 0), entry(8, 1)].into_iter().collect(),
            }]),
            ListUpdate::Paging(Paging::Idle { end: true }),
        ] {
            ws.threads
                .apply(0, ThreadEvent::List { room: ROOM, update });
        }
        ws.host_request(HostRequest::NextUnreadThread, first, window, cx)
    });
    moved.expect("it moves");
    w.settle();
    w.panel = w.ws.read_with(w.cx, |ws, _| ws.layout.focused_panel());
    assert_ne!(w.panel.raw(), first);
    assert_eq!(w.answers(), None, "the next thread's draft is its own");
    w.ws.update_in(w.cx, |ws, window, cx| {
        ws.open_thread(w.panel, 0, ROOM, THREAD, window, cx);
    });
    w.settle();
    w.panel = w.ws.read_with(w.cx, |ws, _| ws.layout.focused_panel());
    w.hold(vec![text(1), text(2)]);
    assert_eq!(w.answers(), Some(2));
    w.cx.dispatch_action(composer::Send::default());
    assert_eq!(w.asked(), ["reply to 2 in thread 7: later"]);
}

/// The question before several messages go stands once, over the composer, in
/// a thread as in its room (B1844): the contract each frame is held to finds
/// a second one.
#[gpui::test]
fn several_of_a_thread_are_asked_about_once(cx: &mut TestAppContext) {
    for place in [In::Room, In::Thread] {
        let mut w = shown(cx, place, KeymapPreset::Kyubi, vec![text(1), text(2)]);
        w.ws.update(w.cx, |ws, cx| {
            let (own, others) = (true, true);
            let rights = RedactRights { own, others };
            ws.accounts[0].redact_rights.insert(ROOM, rights);
            ws.count_messages_in(0, ROOM);
            cx.notify();
        });
        w.select(1);
        w.keys("space shift-down");
        assert_eq!(w.ticked().0, [1, 2]);
        w.keys("delete");
        let ws = &w.ws;
        let asked = w.cx.update(|_, cx| ws.read(cx).snapshot(cx).deleting);
        assert_eq!(asked.map(|q| q.going), Some(2), "{place:?}");
        let id = format!("{}.deleting.confirm", w.panel_id());
        let drawn = w.cx.update(|window, cx| {
            let all = Pressables::drawn(window, cx);
            all.iter().filter(|d| d.id == id).count()
        });
        assert_eq!(drawn, 1, "{place:?}");
    }
}

/// The keys of the other acts reach a thread's message: its link, its
/// source, its text to select a part of, a quote, a pin and a report.
#[gpui::test]
fn the_keys_act_on_a_threads_message(cx: &mut TestAppContext) {
    let rows = vec![text(1), text(2), text(3)];
    let mut w = shown(cx, In::Thread, KeymapPreset::Kyubi, rows);
    w.keys("g g");
    assert_eq!(w.ticked().1, Some(1));
    w.keys("shift-g");
    assert_eq!(w.ticked().1, Some(3));
    w.select(2);
    w.keys("shift-y");
    assert_eq!(w.asked(), ["link to 2"]);
    w.keys("y");
    assert_eq!(w.clipboard().as_deref(), Some("text 2"));
    w.keys("g n");
    assert!(w.status().is_some_and(|said| !said.starts_with("Refused")));
    let host = |w: &mut Shown<'_>, request| {
        let panel = w.panel.raw();
        let done = w.ws.update_in(w.cx, |ws, window, cx| {
            ws.host_request(request, panel, window, cx)
        });
        assert!(done.is_ok(), "{request:?}");
        w.settle();
    };
    host(&mut w, HostRequest::PinSelected);
    assert_eq!(w.asked(), ["pin [2]"]);
    host(&mut w, HostRequest::ReportSelectedEvent);
    let report = |w: &mut Shown<'_>| match w.model() {
        ModelSnap::Thread { report, .. } => report.and_then(|report| report.row),
        _ => panic!("a thread"),
    };
    assert_eq!(report(&mut w), Some(2));
    w.cx.simulate_input("rude");
    w.keys("enter");
    assert_eq!(w.asked(), ["report 2: rude"]);
    w.select(1);
    w.keys("shift-v");
    let open =
        w.ws.read_with(w.cx, |ws, _| ws.text_dialogs.is_open(w.panel.raw()));
    assert!(open, "its text, to select a part of");
    w.keys("escape");
    w.select(3);
    w.keys(">");
    let draft = match w.model() {
        ModelSnap::Thread { draft_chars, .. } => draft_chars,
        _ => panic!("a thread"),
    };
    assert!(draft > "text 3".len(), "a quote to write under");
    w.keys("escape");
    w.select(2);
    w.keys("g s");
    let source = w.ws.read_with(w.cx, |ws, cx| {
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Source { row, .. }) => Some(row),
            _ => None,
        }
    });
    assert_eq!(source, Some(2));
}

/// The mouse alone selects several messages of a thread by their boxes, and
/// the bar in the place of the thread's title copies them; the keys alone do
/// the same.
#[gpui::test]
fn several_messages_of_a_thread_are_selected(cx: &mut TestAppContext) {
    let mut w = shown(
        cx,
        In::Thread,
        KeymapPreset::Kyubi,
        (1..=4).map(text).collect(),
    );
    for row in [1, 3] {
        let tick = format!("{}.tick", w.row_id(row));
        let at = bounds(w.cx, &tick).center();
        click(w.cx, at);
        w.settle();
    }
    assert_eq!(w.ticked().0, [1, 3]);
    let bar = format!("{}.ticked", w.panel_id());
    let copy = drawn(w.cx, &bar, ".copy");
    click(w.cx, copy);
    w.settle();
    let copied = w.clipboard().expect("a copy");
    assert!(copied.contains("text 1") && copied.contains("text 3"));
    assert!(!copied.contains("text 2"), "{copied}");
    let clear = drawn(w.cx, &bar, ".clear");
    click(w.cx, clear);
    w.settle();
    assert_eq!(w.ticked().0, Vec::<u64>::new());

    w.select(4);
    w.keys("x shift-k");
    assert_eq!(w.ticked(), (vec![3, 4], Some(3)));
    w.keys("y");
    let copied = w.clipboard().expect("a copy");
    assert!(copied.contains("text 3") && copied.contains("text 4"));
    w.keys("escape");
    assert_eq!(w.ticked(), (vec![], Some(3)), "the selection stays");
    w.keys("secondary-a");
    assert_eq!(w.ticked().0, [1, 2, 3, 4]);
    // One that is gone is no longer selected.
    w.hold(vec![text(1), text(4)]);
    assert_eq!(w.ticked().0, [1, 4]);
}
