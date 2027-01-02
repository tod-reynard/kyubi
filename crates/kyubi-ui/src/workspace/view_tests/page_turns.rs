// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of when several accounts' requests for older rows go
//! (`page_turns.rs`; D11, D332, bug B55): over the frames of one drag,
//! beside a key press, after an answer, for a panel that closed, for an
//! event panel, and where the system gives no randomness. The expected
//! times come from D332's words and the bounds of one and five seconds, not
//! from the queue's specification.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{Entity, ListOffset, TestAppContext, VisualTestContext, px};
use kyubi_core::layout::{Axis, OpenKind, PanelId, Side};
use kyubi_core::timeline_list::Move;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, PageAnswer};
use kyubi_matrix::account::focused::{FocusCommand, FocusTarget};
use kyubi_matrix::account::links::LinkedEvent;
use kyubi_matrix::account::rows::{RoomKey, RowKey};
use kyubi_matrix::account::threads::{ThreadCommand, ThreadEvent, ThreadKey};
use kyubi_matrix::storage::{AcctId, StoreError};

use super::super::{PanelKind, Workspace};
use super::{message_row, workspace_of};

/// How long a frame takes here, in milliseconds.
const FRAME: u64 = 16;

type Answer = Box<dyn FnOnce(PageAnswer) + Send>;

/// The requests for older rows one account was asked for, unanswered.
type Asked = Arc<Mutex<Vec<Answer>>>;

/// An actor that holds every request for older rows, a timeline's, an event
/// panel's or a thread panel's.
struct Asking {
    acct: AcctId,
    asked: Asked,
}

impl AccountHandle for Asking {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::Paginate { done, .. }
        | Command::Focus(FocusCommand::Paginate { done, .. })
        | Command::Threads(ThreadCommand::Page { done, .. }) = command
            && let Ok(mut asked) = self.asked.lock()
        {
            asked.push(Box::new(move |answer| {
                let _answered = done.send(answer);
            }));
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A window with one panel for each of `count` accounts, side by side, each
/// on a room of a hundred messages at its end, so that nothing is asked yet.
/// Every gap comes from the seed `seed` gives.
struct Window<'a> {
    workspace: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    asked: Vec<Asked>,
    panels: Vec<PanelId>,
    /// The milliseconds since the start.
    now: u64,
}

fn window(
    cx: &mut TestAppContext,
    count: usize,
    seed: Option<fn() -> Result<u64, StoreError>>,
) -> Window<'_> {
    let asked: Vec<Asked> = (0..count).map(|_| Asked::default()).collect();
    let handles = asked
        .iter()
        .map(|asked| {
            let handle: Arc<dyn AccountHandle> = Arc::new(Asking {
                acct: AcctId::new_random(),
                asked: Arc::clone(asked),
            });
            handle
        })
        .collect();
    let (workspace, cx) = workspace_of(cx, handles);
    let panels = (0..count)
        .map(|account| {
            workspace.update_in(cx, |ws, window, cx| {
                if let Some(seed) = seed {
                    ws.page_turns.draw_by(seed);
                }
                let how = if account == 0 {
                    OpenKind::Target
                } else {
                    OpenKind::Beside(Axis::Horizontal, Side::After)
                };
                ws.open_room(account, RoomKey(1), how, window, cx);
                ws.layout.focused_panel()
            })
        })
        .collect();
    let mut window = Window {
        workspace,
        cx,
        asked,
        panels,
        now: 0,
    };
    window.draw();
    for account in 0..count {
        window.workspace.update(window.cx, |ws, cx| {
            let rows = (1..=100).map(|key| message_row(key, false)).collect();
            let reset = vec![eyeball_im::VectorDiff::Reset { values: rows }];
            let model = ws.accounts.get_mut(account).expect("the account");
            let batch = model.apply_timeline(RoomKey(1), reset, &[]);
            ws.timeline_batch(account, RoomKey(1), &batch, cx);
        });
    }
    window.draw();
    assert_eq!(window.counts(), vec![0; count], "far from the start");
    // Opening the rooms asked each account's homeserver too.
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(6_000));
    window.cx.run_until_parked();
    window
}

impl Window<'_> {
    fn draw(&mut self) {
        self.cx.run_until_parked();
        self.cx.update(|window, cx| window.draw(cx).clear(cx));
        self.cx.run_until_parked();
    }

    /// How many requests of each account wait unanswered.
    fn counts(&self) -> Vec<usize> {
        let count = |asked: &Asked| asked.lock().map_or(0, |asked| asked.len());
        self.asked.iter().map(count).collect()
    }

    /// Puts the oldest message of each of `accounts` at the top of its panel,
    /// all in one frame.
    fn scroll_to_start(&mut self, accounts: &[usize]) {
        for account in accounts {
            let panel = self.panels[*account].raw();
            self.workspace.update(self.cx, |ws, cx| {
                let list = ws.lists.list(panel).expect("a list");
                list.scroll_to(ListOffset {
                    item_ix: 0,
                    offset_in_item: px(0.),
                });
                cx.notify();
            });
        }
        self.draw();
    }

    /// Lets `ms` milliseconds pass one by one, and gives each request that
    /// was sent meanwhile: when, and by which account.
    fn pass(&mut self, ms: u64) -> Vec<(u64, usize)> {
        let mut sent = Vec::new();
        let mut before = self.counts();
        for _ in 0..ms {
            self.cx.executor().advance_clock(Duration::from_millis(1));
            self.cx.run_until_parked();
            self.now += 1;
            let after = self.counts();
            for (account, (old, new)) in before.iter().zip(&after).enumerate() {
                sent.extend((*old..*new).map(|_| (self.now, account)));
            }
            before = after;
        }
        sent
    }

    /// Answers `account`'s request with a page that is not the last.
    fn answer(&mut self, account: usize) {
        self.answer_with(
            account,
            PageAnswer::Loaded {
                reached_start: false,
            },
        );
    }

    /// Answers `account`'s request with a failure.
    fn fail(&mut self, account: usize) {
        self.answer_with(account, PageAnswer::Failed);
    }

    fn answer_with(&mut self, account: usize, outcome: PageAnswer) {
        let answer = self.asked[account].lock().ok().and_then(|mut a| a.pop());
        answer.expect("a request waits")(outcome);
        self.cx.run_until_parked();
    }
}

/// B55: one drag brings three accounts' panels to the start of their rows,
/// each in a frame of its own. The first asks at once, and every other one a
/// gap of one to five seconds after the one before.
#[gpui::test]
fn a_drag_over_several_frames_spaces_the_accounts(cx: &mut TestAppContext) {
    let mut window = window(cx, 3, None);
    window.scroll_to_start(&[0]);
    assert_eq!(window.counts(), [1, 0, 0], "the first at once");
    let mut sent = vec![(0, 0)];
    sent.extend(window.pass(FRAME));
    window.scroll_to_start(&[1]);
    sent.extend(window.pass(FRAME));
    window.scroll_to_start(&[2]);
    assert_eq!(window.counts(), [1, 0, 0], "no other in its own frame");
    sent.extend(window.pass(10_000));
    let order: Vec<usize> = sent.iter().map(|(_, account)| *account).collect();
    assert_eq!(order, [0, 1, 2], "one request each, in turn");
    for pair in sent.windows(2) {
        let gap = pair[1].0 - pair[0].0;
        assert!((1_000..=5_000).contains(&gap), "{sent:?}");
    }
}

/// The review's second finding: a frame that asks for two accounts while a
/// third's request still waits shares its queue, so none of them meet.
#[gpui::test]
fn a_second_frame_of_several_accounts_joins_the_queue(cx: &mut TestAppContext) {
    let mut window = window(cx, 4, None);
    window.scroll_to_start(&[0, 1]);
    let first = window.counts().iter().sum::<usize>();
    assert_eq!(first, 1, "one of the two at once");
    let mut sent = window.pass(FRAME);
    window.scroll_to_start(&[2, 3]);
    sent.extend(window.pass(15_000));
    assert_eq!(window.counts(), [1; 4], "one request each");
    assert!(sent[0].0 >= 1_000, "{sent:?}");
    for pair in sent.windows(2) {
        let gap = pair[1].0 - pair[0].0;
        assert!((1_000..=5_000).contains(&gap), "{sent:?}");
    }
}

/// A panel closed before its account's turn sends nothing.
#[gpui::test]
fn a_panel_closed_before_its_turn_sends_nothing(cx: &mut TestAppContext) {
    let mut window = window(cx, 2, None);
    window.scroll_to_start(&[0, 1]);
    let waiting = window.counts().iter().position(|n| *n == 0);
    let waiting = waiting.expect("one of the two waits");
    let panel = window.panels[waiting];
    window.workspace.update_in(window.cx, |ws, w, cx| {
        ws.edit(w, cx, |layout| layout.close(panel));
    });
    window.draw();
    assert_eq!(window.pass(11_000), [], "nothing for the closed panel");
}

/// Opens an event panel of the third account, a tab over the second one's
/// timeline, and gives it `rows` messages.
fn event_panel(window: &mut Window<'_>, rows: u64) {
    let from = window.panels[2];
    window.workspace.update_in(window.cx, |ws, w, cx| {
        let target = FocusTarget::Pinned(RowKey(901));
        ws.open_focused(from, 2, RoomKey(1), target, w, cx);
    });
    window.draw();
    window.workspace.update(window.cx, |ws, cx| {
        let PanelKind::Event(2, _, focus) = ws.panel_kind(ws.layout.focused_panel()) else {
            panic!("an event panel is focused");
        };
        let messages = (1..=rows).map(|key| message_row(key, false)).collect();
        ws.show_focused_rows(focus, 2, messages, Some(RowKey(2)));
        cx.notify();
    });
}

/// An event panel of one account and a timeline of another that reach their
/// starts in one frame take turns too.
#[gpui::test]
fn an_event_panel_and_a_timeline_take_turns(cx: &mut TestAppContext) {
    let mut window = window(cx, 3, None);
    event_panel(&mut window, 3);
    window.scroll_to_start(&[0]);
    let counts = window.counts();
    assert_eq!(counts.iter().sum::<usize>(), 1, "one at once: {counts:?}");
    let sent = window.pass(5_000);
    assert_eq!(sent.len(), 1, "and the other in its turn");
    assert!(sent[0].0 >= 1_000, "{sent:?}");
    assert_eq!(window.counts(), [1, 0, 1]);
}

/// Opens a thread of three messages from the third account's room.
fn thread_panel(window: &mut Window<'_>) {
    let from = window.panels[2];
    window.workspace.update_in(window.cx, |ws, w, cx| {
        ws.open_thread(from, 2, RoomKey(1), ThreadKey(7), w, cx);
    });
    window.draw();
    window.workspace.update(window.cx, |ws, cx| {
        let values = (901..904).map(|key| message_row(key, false)).collect();
        let event = ThreadEvent::Timeline {
            room: RoomKey(1),
            thread: ThreadKey(7),
            diffs: vec![eyeball_im::VectorDiff::Reset { values }],
        };
        ws.threads.apply(2, event);
        cx.notify();
    });
}

/// A thread panel of one account and a timeline of another that reach their
/// starts in one frame take turns, and so does the page that a thread asks
/// for after an answer.
#[gpui::test]
fn a_thread_panel_and_a_timeline_take_turns(cx: &mut TestAppContext) {
    let mut window = window(cx, 3, Some(|| Ok(4_000)));
    thread_panel(&mut window);
    window.scroll_to_start(&[0]);
    let counts = window.counts();
    assert_eq!(counts.iter().sum::<usize>(), 1, "one at once: {counts:?}");
    assert_eq!(window.pass(5_000).len(), 1, "and the other in its turn");
    assert_eq!(window.counts(), [1, 0, 1]);

    // Five seconds on, both answers come in one instant.
    assert_eq!(window.pass(5_000), []);
    window.answer(0);
    window.answer(2);
    let counts = window.counts();
    assert_eq!(counts.iter().sum::<usize>(), 1, "one at once: {counts:?}");
    assert_eq!(window.pass(5_000).len(), 1, "and the other in its turn");
}

/// The presses of an event panel go at once and are noted, a row selected
/// there and a move alike: a timeline that reaches its start right after
/// keeps its distance. The event panel's own first request failed, so that
/// the press asks again.
#[gpui::test]
fn a_press_in_an_event_panel_is_noted(cx: &mut TestAppContext) {
    for by_move in [false, true] {
        let mut window = window(cx, 3, Some(|| Ok(4_000)));
        event_panel(&mut window, 3);
        window.draw();
        assert_eq!(window.counts(), [0, 0, 1], "its first layout asks");
        window.fail(2);
        // Longer than any gap: only the press is near.
        assert_eq!(window.pass(5_001), []);
        window.workspace.update(window.cx, |ws, cx| {
            if by_move {
                ws.move_event_row(Move::Oldest, cx);
            } else {
                ws.select_event_row(1, cx);
            }
        });
        window.cx.run_until_parked();
        assert_eq!(window.counts(), [0, 0, 1], "at the press");
        window.scroll_to_start(&[0]);
        assert_eq!(window.counts(), [0, 0, 1], "the other keeps off");
        assert_eq!(window.pass(6_000), [(10_001, 0)]);
    }
}

/// A request a key press makes goes at once, though another account's waits
/// for its turn. That one then keeps its distance from it: its turn came
/// half a second after the press, so it waits the least gap out and takes a
/// new turn, a whole gap (five seconds with this seed) after the press.
#[gpui::test]
fn a_key_press_goes_at_once_and_the_others_keep_off(cx: &mut TestAppContext) {
    let mut window = window(cx, 3, Some(|| Ok(4_000)));
    window.scroll_to_start(&[0]);
    window.scroll_to_start(&[1]);
    assert_eq!(window.pass(4_500), []);
    window.workspace.update_in(window.cx, |ws, w, cx| {
        let third = ws.layout.focused_panel();
        assert_eq!(ws.panel_kind(third), PanelKind::Timeline(2, RoomKey(1)));
        ws.move_row(Move::Oldest, cx);
        w.refresh();
    });
    assert_eq!(window.counts(), [1, 0, 1], "at the press");
    window.draw();
    assert_eq!(window.pass(6_000), [(9_500, 1)]);
}

/// The page after an answer takes a turn: it does not fall on the turn of
/// another account that waits.
#[gpui::test]
fn the_page_after_an_answer_takes_a_turn(cx: &mut TestAppContext) {
    let mut window = window(cx, 2, Some(|| Ok(4_000)));
    window.scroll_to_start(&[0]);
    window.scroll_to_start(&[1]);
    assert_eq!(window.pass(4_990), []);
    window.answer(0);
    assert_eq!(window.counts(), [0, 0], "not at once");
    assert_eq!(window.pass(6_000), [(5_000, 1), (10_000, 0)]);
}

/// A message that an answer led to, by a link, a search result or the unread
/// place, is selected at a time the server set, so its request takes a turn;
/// the same row selected by the press itself asks at once.
#[gpui::test]
fn a_selection_after_an_answer_takes_a_turn(cx: &mut TestAppContext) {
    let mut window = window(cx, 2, Some(|| Ok(0)));
    window.scroll_to_start(&[0]);
    window.workspace.update_in(window.cx, |ws, w, cx| {
        let row = Some(LinkedEvent::Row(RowKey(1)));
        ws.go_to_linked(1, RoomKey(1), row, w, cx);
    });
    window.cx.run_until_parked();
    assert_eq!(window.counts(), [1, 0]);
    assert_eq!(window.pass(1_500), [(1_000, 1)]);
    window.fail(1);
    window
        .workspace
        .update(window.cx, |ws, cx| ws.select_row(1, cx));
    window.cx.run_until_parked();
    assert_eq!(window.counts(), [1, 1], "the press");
}

/// Where the system gives no randomness nothing is sent, the user is told,
/// and the next press asks again.
#[gpui::test]
fn without_randomness_nothing_is_sent(cx: &mut TestAppContext) {
    let mut window = window(cx, 2, Some(|| Err(StoreError::Random)));
    window.scroll_to_start(&[0, 1]);
    assert_eq!(window.pass(6_000), []);
    let said = window.cx.update(|_, cx| {
        let status = window.workspace.read(cx).status.as_ref();
        status.map(|line| line.text().to_string())
    });
    assert_eq!(
        said.as_deref(),
        Some("No randomness to space the accounts' requests for messages")
    );
    // The requests ended as failures and are not waited for: with randomness
    // back, a press asks.
    window.workspace.update(window.cx, |ws, cx| {
        ws.page_turns.draw_by(|| Ok(0));
        ws.select_row(1, cx);
    });
    window.cx.run_until_parked();
    assert_eq!(window.counts(), [0, 1]);
}
