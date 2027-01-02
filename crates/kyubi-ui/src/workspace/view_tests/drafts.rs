// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the drafts (`drafts.rs`, D412), with a fake account that
//! keeps what it is given to store: one draft in every panel of a room or a
//! thread, when it is written and taken away, what a stored one does to
//! what was typed meanwhile, and the message it answers.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use eyeball_im::VectorDiff;
use gpui::{Entity, EntityInputHandler as _, TestAppContext, VisualTestContext};
use gpui_base::input::TextareaState;
use kyubi_core::layout::{OpenKind, PanelId};
use kyubi_core::replied::Stage;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, SendError};
use kyubi_matrix::account::drafts::{
    Answers, Draft, DraftCommand, DraftPlace, Drafts, FoundReply, StoredReply,
};
use kyubi_matrix::account::links::{LinkCommand, LinkedEvent};
use kyubi_matrix::account::mentions::{DraftMention, DraftText, MentionTo};
use kyubi_matrix::account::quotes::{DraftQuote, QuoteAnswer, QuoteCommand};
use kyubi_matrix::account::rows::{
    QuoteShown, Quoted, ReplyPreview, RoomKey, RowKey, RowPool, Shield, TimelineRow, UserKey,
};
use kyubi_matrix::account::send_as::Target;
use kyubi_matrix::account::threads::ThreadKey;
use kyubi_matrix::storage::AcctId;
use tokio::sync::oneshot;

use super::super::Workspace;
use super::super::drafts::ReplyTo;
use super::{draft, feed, message_row, type_and_send, workspace};
use crate::accounts::composer;

/// What the fake account was asked.
#[derive(Default)]
pub(super) struct Asked {
    /// The question for the stored drafts, unanswered.
    load: Option<oneshot::Sender<Option<Drafts>>>,
    loads: usize,
    /// Each write, and each removal.
    stored: Vec<(DraftPlace, Option<Draft>)>,
    /// How often a stored draft's message was looked for.
    looked: usize,
    /// Where it is found.
    pub(super) found: Option<FoundReply>,
    /// Where the message a draft answers is, when it is gone to.
    pub(super) located: Option<LinkedEvent>,
    /// Whether the store takes nothing.
    full: bool,
    /// The messages sent.
    sent: Vec<DraftText>,
    /// The answers owed for them, where they are held back.
    pub(super) owed: Option<Vec<oneshot::Sender<Result<(), SendError>>>>,
    /// The rows the replies sent answer, and whether each was confirmed.
    replies: Vec<(RowKey, bool)>,
    /// Whether each notifies the person it answers (D695).
    pub(super) notify: Vec<bool>,
    /// Whether `writing.composer.confirm_send` asks.
    pub(super) asks: bool,
    /// The row another account's keys decrypted.
    pooled: Option<RowKey>,
    /// The replied-to messages asked for, and whether by a press.
    quotes: Vec<(u64, bool)>,
    /// The answer owed to the turn among them.
    quote_owed: Option<oneshot::Sender<QuoteAnswer>>,
}

/// An account that keeps what it is asked.
struct Keeping {
    acct: AcctId,
    asked: Arc<Mutex<Asked>>,
}

/// What the account was asked. Its panic is the test's.
fn lock(asked: &Mutex<Asked>) -> MutexGuard<'_, Asked> {
    asked.lock().expect("one test")
}

impl AccountHandle for Keeping {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut asked = lock(&self.asked);
        match command {
            Command::Drafts(DraftCommand::Load { done }) => {
                asked.loads += 1;
                asked.load = Some(done);
            }
            Command::Drafts(DraftCommand::Store { place, draft, done }) => {
                asked.stored.push((place, draft));
                let _answered = done.send(!asked.full);
            }
            Command::Drafts(DraftCommand::FindReply { done, .. }) => {
                asked.looked += 1;
                let _answered = done.send(asked.found.clone());
            }
            Command::Links(LinkCommand::Answered { done, .. }) => {
                let _answered = done.send(asked.located);
            }
            Command::Quotes(QuoteCommand::Turn { quote, done }) => {
                asked.quotes.push((quote, false));
                asked.quote_owed = Some(done);
            }
            Command::Quotes(QuoteCommand::Press { quote, done }) => {
                asked.quotes.push((quote, true));
                let _answered = done.send(QuoteAnswer::Answered);
            }
            Command::Drafts(DraftCommand::Settle { done }) => {
                let _answered = done.send(true);
            }
            Command::SendReply { send_as, done, .. } | Command::SendText { send_as, done, .. }
                if asked.asks && send_as.confirmed_for.is_none() =>
            {
                let _answered = done.send(Err(SendError::ConfirmSend));
            }
            Command::SendReply {
                row,
                confirmed: false,
                done,
                ..
            } if asked.pooled == Some(row) => {
                let _answered = done.send(Err(SendError::NeedsConfirmation));
            }
            Command::SendText { .. } | Command::SendReply { .. } => {
                let (body, done) = match command {
                    Command::SendReply {
                        row,
                        confirmed,
                        body,
                        notify,
                        done,
                        ..
                    } => {
                        asked.replies.push((row, confirmed));
                        asked.notify.push(notify);
                        (body, done)
                    }
                    Command::SendText { body, done, .. } => (body, done),
                    _ => return Ok(()),
                };
                asked.sent.push(body);
                if let Some(owed) = &mut asked.owed {
                    owed.push(done);
                } else {
                    let _answered = done.send(Ok(()));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A window on an account that has joined room 1.
pub(super) struct Window<'a> {
    pub(super) workspace: Entity<Workspace>,
    pub(super) cx: &'a mut VisualTestContext,
    asked: Arc<Mutex<Asked>>,
    acct: AcctId,
}

/// Room 1's own draft.
pub(super) const ROOM: DraftPlace = DraftPlace {
    room: RoomKey(1),
    thread: None,
};

impl<'a> Window<'a> {
    /// The account says that a message a draft answers has changed.
    fn quotes_changed(&mut self) {
        self.workspace.update(self.cx, |ws, cx| {
            ws.drafts.quotes_changed(0, RoomKey(1));
            cx.notify();
        });
        self.cx.run_until_parked();
    }

    pub(super) fn new(cx: &'a mut TestAppContext) -> Self {
        let acct = AcctId::new_random();
        let asked = Arc::<Mutex<Asked>>::default();
        let handle = Keeping {
            acct,
            asked: Arc::clone(&asked),
        };
        let (workspace, cx) = workspace(cx, Arc::new(handle));
        Self {
            workspace,
            cx,
            asked,
            acct,
        }
    }

    /// Opens room 1.
    pub(super) fn open(&mut self, kind: OpenKind) -> PanelId {
        self.workspace.update_in(self.cx, |ws, window, cx| {
            ws.open_room(0, RoomKey(1), kind, window, cx);
        });
        self.cx.run_until_parked();
        self.focused()
    }

    /// Splits the group and opens the focused panel's room there again
    /// (D105, D112).
    pub(super) fn split(&mut self) -> PanelId {
        self.cx.dispatch_action(crate::actions::SplitRight);
        self.cx.run_until_parked();
        self.cx.dispatch_action(crate::actions::palette::Confirm);
        self.cx.run_until_parked();
        self.focused()
    }

    pub(super) fn focused(&mut self) -> PanelId {
        let workspace = &self.workspace;
        self.cx
            .update(|_, cx| workspace.read(cx).layout.focused_panel())
    }

    /// Answers the question for the stored drafts.
    pub(super) fn answer(&mut self, drafts: Option<Drafts>) {
        let load = self.asked().load.take();
        let _gone = load.expect("the store is asked").send(drafts);
        self.cx.run_until_parked();
    }

    pub(super) fn asked(&self) -> MutexGuard<'_, Asked> {
        lock(&self.asked)
    }

    /// The writes since this was last asked.
    pub(super) fn stored(&self) -> Vec<(DraftPlace, Option<Draft>)> {
        std::mem::take(&mut self.asked().stored)
    }

    pub(super) fn text(&mut self, panel: PanelId) -> String {
        draft(&self.workspace, self.cx, panel, false)
    }

    /// Focuses the composer of the focused panel and types `keys`.
    pub(super) fn typed(&mut self, keys: &str) {
        self.workspace.update_in(self.cx, |ws, window, cx| {
            let at = ws.messages_at(ws.layout.focused_panel());
            ws.focus_composer_at(at.expect("a composer"), window, cx);
        });
        self.cx.run_until_parked();
        self.cx.simulate_input(keys);
        self.cx.run_until_parked();
    }

    /// Lets the draft rest.
    pub(super) fn rest(&mut self) {
        self.cx
            .background_executor
            .advance_clock(Duration::from_millis(500));
        self.cx.run_until_parked();
    }

    pub(super) fn reply_to(&mut self, panel: PanelId) -> Option<RowKey> {
        let workspace = &self.workspace;
        self.cx.update(|_, cx| {
            let ui = workspace.read(cx).timeline_ui.get(&panel.raw())?;
            ui.reply_to.map(|reply| reply.row)
        })
    }

    /// Has the composer of `panel` answer row `row`.
    fn reply(&mut self, panel: PanelId, row: u64) {
        let target = Target {
            acct: self.acct,
            room: RoomKey(1),
        };
        self.workspace.update(self.cx, |ws, cx| {
            ws.timeline_ui.entry(panel.raw()).or_default().reply_to =
                Some(ReplyTo::of(row, target));
            cx.notify();
        });
        self.cx.run_until_parked();
    }
}

fn written(text: &str) -> Draft {
    Draft {
        text: text.into(),
        answers: None,
        notify: true,
    }
}

/// What is typed in one panel of a room shows in the other, with the
/// message it answers, a panel opened later starts from it, and a closed
/// one leaves it. A thread's draft is its own.
#[gpui::test]
fn a_room_has_one_draft_in_every_panel(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let first = w.open(OpenKind::Target);
    let second = w.split();
    assert_ne!(first, second);
    assert_eq!(w.asked().loads, 1, "one question an account");
    w.answer(Some(Vec::new()));
    w.typed("hello");
    assert_eq!(w.text(first), "hello");
    w.reply(first, 5);
    assert_eq!(w.reply_to(second), Some(RowKey(5)));
    // The panel goes in the frame after the last key.
    w.cx.simulate_input("!");
    w.cx.dispatch_action(crate::actions::Close);
    w.cx.run_until_parked();
    assert_eq!(w.text(first), "hello!");
    w.workspace.update_in(w.cx, |ws, window, cx| {
        ws.open_thread(first, 0, RoomKey(1), ThreadKey(7), window, cx);
    });
    w.cx.run_until_parked();
    let thread = w.focused();
    assert_eq!(draft(&w.workspace, w.cx, thread, true), "");
    w.typed("in the thread");
    assert_eq!(w.text(first), "hello!");
    w.workspace.update_in(w.cx, |ws, window, cx| {
        ws.activate_panel(first.raw(), window, cx);
    });
    let third = w.split();
    assert_eq!(w.text(third), "hello!");
    assert_eq!(w.reply_to(third), Some(RowKey(5)));
}

/// A draft is written once it has rested, once, and taken away as soon as
/// it is empty; one the store did not take is written again with the next
/// change.
#[gpui::test]
fn a_draft_is_stored_once_it_rests(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let panel = w.open(OpenKind::Target);
    w.answer(Some(Vec::new()));
    assert_eq!(w.stored(), [], "nothing was typed");
    w.typed("a");
    w.cx.background_executor
        .advance_clock(Duration::from_millis(400));
    w.typed("b");
    w.cx.background_executor
        .advance_clock(Duration::from_millis(400));
    w.cx.run_until_parked();
    assert_eq!(w.stored(), [], "it did not rest");
    w.rest();
    assert_eq!(w.stored(), [(ROOM, Some(written("ab")))]);
    w.rest();
    assert_eq!(w.stored(), [], "it is stored");
    w.reply(panel, 5);
    w.rest();
    let answers = Draft {
        text: "ab".into(),
        answers: Some(Answers::Row(RowKey(5))),
        notify: true,
    };
    assert_eq!(w.stored(), [(ROOM, Some(answers))]);
    // `escape` takes the reply target, and the text is deleted.
    w.cx.simulate_keystrokes("escape");
    w.cx.simulate_keystrokes("backspace backspace");
    w.cx.run_until_parked();
    assert_eq!(w.stored(), [(ROOM, None)], "at once");
    w.rest();
    assert_eq!(w.stored(), []);

    w.asked().full = true;
    w.typed("c");
    w.rest();
    assert_eq!(w.stored(), [(ROOM, Some(written("c")))]);
    w.cx.simulate_keystrokes("backspace");
    w.cx.run_until_parked();
    assert_eq!(w.stored(), [(ROOM, None)]);
}

/// A stored draft comes back with its mentions; one that arrives after
/// typing has begun is dropped and written over.
#[gpui::test]
fn a_stored_draft_comes_back_unless_something_was_typed(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let first = w.open(OpenKind::Target);
    let mention = DraftText {
        text: "ask @Carol".to_owned(),
        mentions: vec![DraftMention {
            range: 4..10,
            to: MentionTo::User(UserKey(9)),
        }],
        ..DraftText::default()
    };
    let stored = Draft {
        text: mention.clone(),
        answers: None,
        notify: true,
    };
    w.answer(Some(vec![(ROOM, stored)]));
    assert_eq!(w.text(first), "ask @Carol");
    w.rest();
    assert_eq!(w.stored(), [], "it is stored already");
    let mut more = mention;
    more.text.push_str(" now");
    w.typed(" now");
    w.rest();
    let more = Draft {
        text: more,
        answers: None,
        notify: true,
    };
    assert_eq!(w.stored(), [(ROOM, Some(more))], "the mention stays one");
    // The mention goes as one.
    w.cx.simulate_keystrokes("backspace backspace backspace backspace backspace");
    w.cx.run_until_parked();
    assert_eq!(w.text(first), "ask ");
}

#[gpui::test]
fn what_was_typed_stands_against_a_stored_draft(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let first = w.open(OpenKind::Target);
    w.typed("new");
    w.answer(Some(vec![(ROOM, written("old"))]));
    assert_eq!(w.text(first), "new");
    w.rest();
    assert_eq!(w.stored(), [(ROOM, Some(written("new")))]);
}

/// A draft emptied before the store answered takes the stored one away.
#[gpui::test]
fn an_emptied_draft_takes_the_stored_one_away(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let first = w.open(OpenKind::Target);
    w.typed("n");
    w.cx.simulate_keystrokes("backspace");
    w.cx.run_until_parked();
    assert_eq!(w.stored(), [(ROOM, None)]);
    w.answer(Some(vec![(ROOM, written("old"))]));
    assert_eq!(w.text(first), "");
    w.rest();
    assert_eq!(w.stored(), []);
}

/// A sent message is no draft any more, in any panel and in the store,
/// also when its panel was closed before it was queued; what was typed on
/// is kept.
#[gpui::test]
fn a_sent_draft_is_gone(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let first = w.open(OpenKind::Target);
    w.answer(Some(Vec::new()));
    let second = w.split();
    type_and_send(&w.workspace, w.cx, second, false, "sent");
    assert_eq!(
        (w.text(first), w.text(second)),
        (String::new(), String::new())
    );
    assert_eq!(w.stored(), [], "it never rested");

    w.asked().owed = Some(Vec::new());
    type_and_send(&w.workspace, w.cx, second, false, "late");
    w.rest();
    assert_eq!(w.stored(), [(ROOM, Some(written("late")))]);
    w.cx.dispatch_action(crate::actions::Close);
    w.cx.run_until_parked();
    assert_eq!(w.text(first), "late");
    let owed = w.asked().owed.as_mut().and_then(Vec::pop);
    let _gone = owed.expect("an answer").send(Ok(()));
    w.cx.run_until_parked();
    assert_eq!(w.text(first), "");
    assert_eq!(w.stored(), [(ROOM, None)]);

    type_and_send(&w.workspace, w.cx, first, false, "one");
    w.cx.simulate_input(" two");
    let owed = w.asked().owed.as_mut().and_then(Vec::pop);
    let _gone = owed.expect("an answer").send(Ok(()));
    w.cx.run_until_parked();
    let left = w.text(first);
    assert!(left.contains("one") && left.contains(" two"), "{left}");
}

/// The message a stored draft answers is looked for as rows arrive. Until
/// it is found the draft is not sent, `escape` drops it, and what is stored
/// still names it.
#[gpui::test]
fn a_stored_reply_waits_for_its_message(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let panel = w.open(OpenKind::Target);
    let answers = StoredReply::of("$earlier:example.org").map(Answers::Stored);
    let stored = Draft {
        text: "yes".into(),
        answers,
        notify: true,
    };
    w.answer(Some(vec![(ROOM, stored.clone())]));
    assert_eq!(w.asked().looked, 0, "no row is loaded");
    feed(&w.workspace, w.cx, push(&[3]));
    assert_eq!(w.asked().looked, 1);
    assert_eq!(w.reply_to(panel), None);
    let waits = format!("composer-{}-reply", panel.raw());
    let drawn = |w: &mut Window<'_>| {
        w.cx.update(|window, cx| window.draw(cx).clear(cx));
        w.cx.debug_bounds(Box::leak(waits.clone().into_boxed_str()))
            .is_some()
    };
    assert!(drawn(&mut w), "the panel says what it waits for");
    w.typed("!");
    w.cx.dispatch_action(composer::Send::default());
    w.cx.run_until_parked();
    assert_eq!(w.asked().sent, []);
    w.rest();
    let mut changed = stored;
    changed.text = "yes!".into();
    assert_eq!(w.stored(), [(ROOM, Some(changed))]);

    w.asked().found = Some(FoundReply::Row(RowKey(2)));
    feed(&w.workspace, w.cx, push(&[2]));
    assert_eq!(w.reply_to(panel), Some(RowKey(2)));
    w.rest();
    assert_eq!(w.stored(), [], "it is the same draft");
    w.cx.dispatch_action(composer::Send::default());
    w.cx.run_until_parked();
    assert_eq!(w.asked().sent, ["yes!".into()]);
    assert_eq!(w.stored(), [(ROOM, None)]);
}

#[gpui::test]
fn escape_drops_a_reply_that_waits(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let panel = w.open(OpenKind::Target);
    let stored = Draft {
        text: "yes".into(),
        answers: StoredReply::of("$earlier:example.org").map(Answers::Stored),
        notify: true,
    };
    w.answer(Some(vec![(ROOM, stored)]));
    w.typed("!");
    w.cx.simulate_keystrokes("escape");
    w.cx.dispatch_action(composer::Send::default());
    w.cx.run_until_parked();
    assert_eq!(w.asked().sent, ["yes!".into()]);
    assert_eq!(w.text(panel), "");
}

/// A composer in which an IME composition is open takes a draft changed
/// elsewhere once the composition ends.
#[gpui::test]
fn a_composition_is_left_alone(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let first = w.open(OpenKind::Target);
    w.answer(Some(Vec::new()));
    let second = w.split();
    let composer = |w: &mut Window<'_>, panel: PanelId| {
        let workspace = &w.workspace;
        w.cx.update(|_, cx| workspace.read(cx).composers[&panel.raw()].clone())
    };
    let composing = composer(&mut w, second);
    composing.update_in(w.cx, |state, window, cx| {
        state.replace_and_mark_text_in_range(None, "か", None, window, cx);
    });
    w.cx.run_until_parked();
    assert_eq!(w.text(first), "か", "a composition shows in the others");
    let other = composer(&mut w, first);
    other.update_in(w.cx, |state, window, cx| {
        state.set_value("elsewhere", window, cx);
        cx.notify();
    });
    w.workspace.update(w.cx, |_, cx| cx.notify());
    w.cx.run_until_parked();
    assert_eq!(w.text(second), "か");
    composing.update_in(w.cx, TextareaState::unmark_text);
    w.workspace.update(w.cx, |_, cx| cx.notify());
    w.cx.run_until_parked();
    assert_eq!(
        (w.text(first), w.text(second)),
        ("elsewhere".into(), "elsewhere".into())
    );
}

/// The drafts that have not rested are stored when the window closes.
#[gpui::test]
fn a_closing_window_stores_its_drafts(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let _panel = w.open(OpenKind::Target);
    w.answer(Some(Vec::new()));
    w.typed("half a tho");
    let answers = w
        .workspace
        .update(w.cx, |ws, cx| ws.save_drafts_now(cx).len());
    assert_eq!(answers, 2, "the write, and that all before it is done");
    assert_eq!(w.stored(), [(ROOM, Some(written("half a tho")))]);
    let answers = w
        .workspace
        .update(w.cx, |ws, cx| ws.save_drafts_now(cx).len());
    assert_eq!(answers, 1, "a write that was begun is waited for");
}

/// A reply that waits for `writing.composer.confirm_send` keeps its target, stored
/// and in the room's other panels, and no other panel sends it meanwhile.
#[gpui::test]
fn a_reply_that_waits_for_the_user_stays_a_reply(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let first = w.open(OpenKind::Target);
    w.answer(Some(Vec::new()));
    let second = w.split();
    w.asked().asks = true;
    w.typed("yes");
    w.reply(second, 5);
    w.rest();
    let answers = Draft {
        text: "yes".into(),
        answers: Some(Answers::Row(RowKey(5))),
        notify: true,
    };
    assert_eq!(w.stored(), [(ROOM, Some(answers))]);
    w.cx.dispatch_action(composer::Send::default());
    w.cx.run_until_parked();
    let asks = |w: &mut Window<'_>, panel: PanelId| {
        let workspace = &w.workspace;
        w.cx.update(|_, cx| {
            let ui = workspace.read(cx).timeline_ui.get(&panel.raw());
            ui.is_some_and(|ui| ui.send_confirm.is_some())
        })
    };
    assert!(asks(&mut w, second));
    w.rest();
    assert_eq!(w.stored(), [], "it is the same draft");
    assert_eq!(w.reply_to(first), Some(RowKey(5)));
    w.workspace.update_in(w.cx, |ws, window, cx| {
        ws.activate_panel(first.raw(), window, cx);
    });
    w.typed("!");
    w.cx.dispatch_action(composer::Send::default());
    w.cx.run_until_parked();
    assert!(!asks(&mut w, first), "one panel asks");
    assert_eq!(w.asked().sent, []);

    // The text went on, and what was sent is answered.
    w.workspace.update_in(w.cx, |ws, window, cx| {
        ws.activate_panel(second.raw(), window, cx);
    });
    w.cx.dispatch_action(crate::accounts::send_as::Confirm);
    w.cx.run_until_parked();
    assert_eq!(w.asked().replies, [(RowKey(5), false)]);
    assert_eq!(w.asked().sent, ["yes".into()]);
    assert_eq!((w.reply_to(first), w.reply_to(second)), (None, None));
    assert_eq!(w.text(first), "yes!", "what was typed since stays");
}

/// While a draft is being sent, no panel of the room sends it again, not
/// even one opened after the panel that sent it was closed.
#[gpui::test]
fn a_draft_is_sent_once(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let first = w.open(OpenKind::Target);
    w.answer(Some(Vec::new()));
    let second = w.split();
    w.asked().owed = Some(Vec::new());
    w.typed("once");
    w.reply(second, 5);
    let send = |w: &mut Window<'_>| {
        w.cx.dispatch_action(composer::Send::default());
        w.cx.run_until_parked();
    };
    send(&mut w);
    w.cx.dispatch_action(crate::actions::Close);
    w.cx.run_until_parked();
    assert_eq!(w.focused(), first);
    w.typed("");
    send(&mut w);
    assert_eq!(w.asked().sent, ["once".into()]);
    // It failed, and what it answers was not lost with the closed panel.
    let owed = w.asked().owed.take().expect("held back");
    for done in owed {
        let _gone = done.send(Err(SendError::Gone));
    }
    w.cx.run_until_parked();
    assert_eq!(w.reply_to(first), Some(RowKey(5)));
    send(&mut w);
    assert_eq!(w.asked().replies, [(RowKey(5), false); 2]);
    assert_eq!((w.text(first), w.reply_to(first)), (String::new(), None));
}

/// The message a stored draft answers is found while an IME composition is
/// open: the composer takes it and keeps what is composed.
#[gpui::test]
fn a_found_message_leaves_a_composition_alone(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let panel = w.open(OpenKind::Target);
    let stored = Draft {
        text: DraftText::default(),
        answers: StoredReply::of("$earlier:example.org").map(Answers::Stored),
        notify: true,
    };
    w.answer(Some(vec![(ROOM, stored)]));
    let composer = {
        let workspace = &w.workspace;
        w.cx.update(|_, cx| workspace.read(cx).composers[&panel.raw()].clone())
    };
    composer.update_in(w.cx, |state, window, cx| {
        state.replace_and_mark_text_in_range(None, "にほん", None, window, cx);
    });
    w.cx.run_until_parked();
    w.asked().found = Some(FoundReply::Row(RowKey(2)));
    let row = VectorDiff::PushFront {
        value: message_row(2, false),
    };
    feed(&w.workspace, w.cx, vec![row]);
    assert_eq!(w.reply_to(panel), Some(RowKey(2)));
    composer.update_in(w.cx, |state, window, cx| {
        state.replace_text_in_range(None, "日本", window, cx);
    });
    w.workspace.update(w.cx, |_, cx| cx.notify());
    w.cx.run_until_parked();
    assert_eq!(w.text(panel), "日本");
    assert_eq!(w.reply_to(panel), Some(RowKey(2)));
}

/// A reply to a message another account's keys decrypted asks before it is
/// sent, also where a stored draft brought it back; and what was confirmed
/// is asked again once no panel shows the draft.
#[gpui::test]
fn a_kept_reply_to_a_pooled_message_asks(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let panel = w.open(OpenKind::Target);
    let stored = Draft {
        text: "yes".into(),
        answers: StoredReply::of("$earlier:example.org").map(Answers::Stored),
        notify: true,
    };
    w.answer(Some(vec![(ROOM, stored)]));
    w.asked().found = Some(FoundReply::Row(RowKey(2)));
    w.asked().pooled = Some(RowKey(2));
    let mut pooled = message_row(2, false);
    pooled.pool = Some(RowPool::Shown {
        by: AcctId::new_random(),
        room: RoomKey(1),
        shield: Shield::None,
    });
    feed(
        &w.workspace,
        w.cx,
        vec![VectorDiff::PushFront { value: pooled }],
    );
    w.typed("!");
    let send = |w: &mut Window<'_>| {
        w.cx.dispatch_action(composer::Send::default());
        w.cx.run_until_parked();
    };
    let confirmed = |w: &mut Window<'_>, panel: PanelId| {
        let workspace = &w.workspace;
        w.cx.update(|_, cx| {
            let ui = workspace.read(cx).timeline_ui.get(&panel.raw())?;
            ui.reply_to.map(|reply| reply.confirmed)
        })
    };
    send(&mut w);
    assert_eq!(w.asked().sent, []);
    w.cx.dispatch_action(crate::accounts::pooled_row::Continue);
    w.cx.run_until_parked();
    assert_eq!(confirmed(&mut w, panel), Some(true));

    w.cx.dispatch_action(crate::actions::Close);
    w.cx.run_until_parked();
    let again = w.open(OpenKind::Target);
    assert_eq!(confirmed(&mut w, again), Some(false));
    w.typed("");
    send(&mut w);
    w.cx.dispatch_action(crate::accounts::pooled_row::Continue);
    w.cx.run_until_parked();
    send(&mut w);
    assert_eq!(w.asked().replies, [(RowKey(2), true)]);
    assert_eq!(w.text(again), "");
}

/// The rows `keys`, each put before the ones that are there.
pub(super) fn push(keys: &[u64]) -> Vec<VectorDiff<TimelineRow>> {
    keys.iter()
        .map(|key| VectorDiff::PushFront {
            value: message_row(*key, false),
        })
        .collect()
}

/// What the account has found of the message a stored draft answers, which
/// no row stands for.
pub(super) fn quote(shown: QuoteShown, by: Option<(AcctId, RoomKey)>) -> FoundReply {
    let stage = match shown {
        QuoteShown::Loading => Stage::NotAsked,
        QuoteShown::Failed => Stage::Failed,
        QuoteShown::Deleted => Stage::Deleted,
        QuoteShown::Refused => Stage::Refused,
        QuoteShown::Pooled | QuoteShown::Undecryptable => Stage::Undecryptable,
        QuoteShown::Own | QuoteShown::Ignored => Stage::Readable,
    };
    let named = matches!(
        shown,
        QuoteShown::Own | QuoteShown::Pooled | QuoteShown::Undecryptable
    );
    FoundReply::Quote(DraftQuote {
        row: RowKey(900),
        preview: Arc::new(ReplyPreview {
            quoted: Some(Quoted { number: 4, stage }),
            shown,
            sender_name: if named { "Dave" } else { "" }.to_owned(),
            by,
            ..ReplyPreview::default()
        }),
        own: named.then_some(false),
    })
}

/// A draft that answers a message its timeline has not loaded is sent as
/// that reply once the account has found it, and not before; where it
/// cannot be answered, it stays and the window says why (D692).
#[gpui::test]
fn a_reply_that_waits_is_sent_once_its_message_is_found(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let panel = w.open(OpenKind::Target);
    let stored = Draft {
        text: "yes".into(),
        answers: StoredReply::of("$earlier:example.org").map(Answers::Stored),
        notify: true,
    };
    w.answer(Some(vec![(ROOM, stored)]));
    feed(&w.workspace, w.cx, push(&[1]));
    w.typed("!");
    for (shown, why) in [
        (QuoteShown::Loading, "still loading"),
        (QuoteShown::Failed, "could not be loaded"),
        (QuoteShown::Refused, "does not exist"),
        (QuoteShown::Ignored, "someone you ignore"),
        (QuoteShown::Deleted, "was deleted"),
    ] {
        w.asked().found = Some(quote(shown, None));
        w.quotes_changed();
        w.cx.dispatch_action(composer::Send::default());
        w.cx.run_until_parked();
        assert_eq!(w.asked().sent, []);
        let workspace = &w.workspace;
        let status = w.cx.update(|_, cx| {
            let status = workspace.read(cx).status.as_ref();
            status.map(|status| status.text().to_string())
        });
        let status = status.unwrap_or_default();
        assert!(status.contains(why), "{status}");
    }
    assert_eq!(w.text(panel), "yes!", "the draft stays");

    w.asked().found = Some(quote(QuoteShown::Own, None));
    w.quotes_changed();
    w.cx.dispatch_action(composer::Send::default());
    w.cx.run_until_parked();
    assert_eq!(w.asked().replies, [(RowKey(900), false)]);
    assert_eq!(w.text(panel), "");
    // It answers nothing any more.
    w.typed("next");
    w.cx.dispatch_action(composer::Send::default());
    w.cx.run_until_parked();
    assert_eq!(w.asked().replies.len(), 1);
    assert_eq!(w.asked().sent.len(), 2);
}

/// The message may be loaded while the reply to it is on its way: the draft
/// is answered for all the same.
#[gpui::test]
fn a_message_loaded_while_its_reply_is_sent_is_answered(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let panel = w.open(OpenKind::Target);
    let stored = Draft {
        text: "yes".into(),
        answers: StoredReply::of("$earlier:example.org").map(Answers::Stored),
        notify: true,
    };
    w.answer(Some(vec![(ROOM, stored)]));
    w.asked().found = Some(quote(QuoteShown::Own, None));
    feed(&w.workspace, w.cx, push(&[1]));
    w.asked().owed = Some(Vec::new());
    w.cx.dispatch_action(composer::Send::default());
    w.cx.run_until_parked();
    w.asked().found = Some(FoundReply::Row(RowKey(2)));
    let row = VectorDiff::PushFront {
        value: message_row(2, false),
    };
    feed(&w.workspace, w.cx, vec![row]);
    assert_eq!(w.reply_to(panel), Some(RowKey(2)));
    let owed = w.asked().owed.take().expect("the answers owed");
    for done in owed {
        let _answered = done.send(Ok(()));
    }
    w.cx.run_until_parked();
    assert_eq!(w.asked().replies, [(RowKey(900), false)]);
    assert_eq!((w.text(panel), w.reply_to(panel)), (String::new(), None));
}

/// Another account's keys decrypted the message: the reply asks first, and
/// goes once the user has said yes (D46).
#[gpui::test]
fn a_reply_that_waits_for_a_pooled_message_asks(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let panel = w.open(OpenKind::Target);
    let stored = Draft {
        text: "yes".into(),
        answers: StoredReply::of("$earlier:example.org").map(Answers::Stored),
        notify: true,
    };
    w.answer(Some(vec![(ROOM, stored)]));
    let by = (AcctId::new_random(), RoomKey(1));
    w.asked().found = Some(quote(QuoteShown::Pooled, Some(by)));
    w.asked().pooled = Some(RowKey(900));
    feed(&w.workspace, w.cx, push(&[1]));
    w.typed("!");
    let send = |w: &mut Window<'_>| {
        w.cx.dispatch_action(composer::Send::default());
        w.cx.run_until_parked();
    };
    let asks = |w: &mut Window<'_>| {
        let workspace = &w.workspace;
        w.cx.update(|_, cx| {
            let ui = workspace.read(cx).timeline_ui.get(&panel.raw());
            ui.is_some_and(|ui| ui.confirm.is_some())
        })
    };
    send(&mut w);
    assert_eq!(w.asked().sent, []);
    assert!(asks(&mut w));
    w.cx.dispatch_action(crate::accounts::pooled_row::Cancel);
    w.cx.run_until_parked();
    send(&mut w);
    assert!(asks(&mut w), "it asks again after no");
    w.cx.dispatch_action(crate::accounts::pooled_row::Continue);
    w.cx.run_until_parked();
    send(&mut w);
    assert_eq!(w.asked().replies, [(RowKey(900), true)]);
    assert_eq!(w.text(panel), "");
}

/// The message a draft answers is asked for when its composer is on screen,
/// and *Try again* stands beside it after a failure.
#[gpui::test]
fn the_message_a_draft_answers_is_asked_for(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let panel = w.open(OpenKind::Target);
    let stored = Draft {
        text: "yes".into(),
        answers: StoredReply::of("$earlier:example.org").map(Answers::Stored),
        notify: true,
    };
    w.answer(Some(vec![(ROOM, stored)]));
    w.asked().found = Some(quote(QuoteShown::Loading, None));
    feed(&w.workspace, w.cx, push(&[1]));
    w.quotes_changed();
    assert_eq!(w.asked().quotes, [(4, false)], "its turn came at once");
    w.asked().found = Some(quote(QuoteShown::Failed, None));
    w.quotes_changed();
    // What came of it is said before the turn is answered.
    w.asked().quote_owed = None;
    w.cx.run_until_parked();
    let id = format!("kyubi.panel.timeline.{}.reply.retry", panel.raw());
    super::click(w.cx, Box::leak(id.into_boxed_str()));
    assert_eq!(w.asked().quotes, [(4, false), (4, true)]);
}

/// A write that failed is tried again by itself.
#[gpui::test]
fn a_failed_write_is_tried_again(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let _panel = w.open(OpenKind::Target);
    w.answer(Some(Vec::new()));
    w.asked().full = true;
    w.typed("a");
    w.rest();
    assert_eq!(w.stored().len(), 1);
    w.asked().full = false;
    for writes in [1, 0] {
        w.cx.background_executor
            .advance_clock(Duration::from_secs(5));
        w.cx.run_until_parked();
        assert_eq!(w.stored().len(), writes);
    }
}
