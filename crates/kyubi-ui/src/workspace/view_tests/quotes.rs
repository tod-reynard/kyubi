// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the messages that replies answer (`quotes.rs`, D690,
//! D691), with fake accounts that hold what they are asked: that only what
//! is on screen is asked for, one message at a time and in its account's
//! turn, and that *Try again* asks once more after a failure. The expected
//! behaviour comes from the records' words, not from the core's
//! specification.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use eyeball_im::VectorDiff;
use gpui::{Entity, ListOffset, TestAppContext, VisualTestContext, px};
use kyubi_core::layout::{Axis, OpenKind, PanelId, Side};
use kyubi_core::replied::Stage;
use kyubi_matrix::account::actor::{AccountHandle, AccountState, ActorGone, Command};
use kyubi_matrix::account::quotes::{QuoteAnswer, QuoteCommand};
use kyubi_matrix::account::rows::{
    QuoteShown, QuoteText, Quoted, ReplyPreview, RoomKey, RowKey, TimelineRow,
};
use kyubi_matrix::account::threads::{ThreadEvent, ThreadKey};
use kyubi_matrix::storage::AcctId;
use tokio::sync::oneshot;

use super::super::Workspace;
use super::super::quotes::actions::LoadReplied;
use super::navigator::painted_over;
use super::{click, message_row, workspace_of};

/// What an account was asked for: the message, whether by a press, and the
/// answer owed.
type Asked = Arc<Mutex<Vec<(u64, bool, oneshot::Sender<QuoteAnswer>)>>>;

struct Holding {
    acct: AcctId,
    asked: Asked,
}

impl AccountHandle for Holding {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let asked = match command {
            Command::Quotes(QuoteCommand::Turn { quote, done }) => (quote, false, done),
            Command::Quotes(QuoteCommand::Press { quote, done }) => (quote, true, done),
            _ => return Ok(()),
        };
        let mut all = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        all.push(asked);
        drop(all);
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// The quote of message `number`, of which nothing is known yet.
fn unasked(number: u64) -> ReplyPreview {
    ReplyPreview {
        quoted: Some(Quoted {
            number,
            stage: Stage::NotAsked,
        }),
        ..ReplyPreview::default()
    }
}

/// The quote of message `number` that could not be loaded.
fn failed(number: u64) -> ReplyPreview {
    ReplyPreview {
        quoted: Some(Quoted {
            number,
            stage: Stage::Failed,
        }),
        shown: QuoteShown::Failed,
        ..ReplyPreview::default()
    }
}

/// The quote of message `number` that was found.
fn found(number: u64) -> ReplyPreview {
    ReplyPreview {
        quoted: Some(Quoted {
            number,
            stage: Stage::Readable,
        }),
        shown: QuoteShown::Own,
        sender_name: "Dave".to_owned(),
        text: Some(QuoteText::Said("what it says".to_owned())),
        ..ReplyPreview::default()
    }
}

/// Row `key`, which answers a message as `quote` shows it.
fn answering(key: u64, quote: ReplyPreview) -> TimelineRow {
    TimelineRow {
        reply: Some(Arc::new(quote)),
        ..message_row(key, false)
    }
}

/// A window with a panel for each of `count` accounts, side by side, on a
/// room whose hundred messages each answer the message of their number.
struct Window<'a> {
    workspace: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    asked: Vec<Asked>,
    panels: Vec<PanelId>,
}

impl<'a> Window<'a> {
    fn new(cx: &'a mut TestAppContext, count: usize) -> Self {
        let mut w = Self::empty(cx, count);
        for account in 0..count {
            let rows = (1..=100).map(|key| answering(key, unasked(key))).collect();
            w.feed_only(account, vec![VectorDiff::Reset { values: rows }]);
        }
        w.draw();
        w
    }

    fn empty(cx: &'a mut TestAppContext, count: usize) -> Self {
        let asked: Vec<Asked> = (0..count).map(|_| Asked::default()).collect();
        let handles = asked
            .iter()
            .map(|asked| {
                let handle: Arc<dyn AccountHandle> = Arc::new(Holding {
                    acct: AcctId::new_random(),
                    asked: Arc::clone(asked),
                });
                handle
            })
            .collect();
        let (workspace, cx) = workspace_of(cx, handles);
        let panels = (0..count)
            .map(|account| {
                let how = if account == 0 {
                    OpenKind::Target
                } else {
                    OpenKind::Beside(Axis::Horizontal, Side::After)
                };
                workspace.update_in(cx, |ws, window, cx| {
                    ws.open_room(account, RoomKey(1), how, window, cx);
                    ws.layout.focused_panel()
                })
            })
            .collect();
        let mut w = Self {
            workspace,
            cx,
            asked,
            panels,
        };
        w.draw();
        // Opening the rooms took a turn of each account.
        w.cx.executor().advance_clock(Duration::from_secs(6));
        w.draw();
        w
    }

    fn draw(&mut self) {
        self.cx.run_until_parked();
        self.cx.update(|window, cx| window.draw(cx).clear(cx));
        self.cx.run_until_parked();
    }

    fn feed_only(&mut self, account: usize, diffs: Vec<VectorDiff<TimelineRow>>) {
        self.workspace.update(self.cx, |ws, cx| {
            let model = ws.accounts.get_mut(account).expect("the account");
            let batch = model.apply_timeline(RoomKey(1), diffs, &[]);
            ws.timeline_batch(account, RoomKey(1), &batch, cx);
        });
    }

    fn feed(&mut self, account: usize, diffs: Vec<VectorDiff<TimelineRow>>) {
        self.feed_only(account, diffs);
        self.draw();
    }

    /// The row of message `number` shows `quote` from now on.
    fn becomes(&mut self, account: usize, quote: ReplyPreview) {
        let number = quote.quoted.expect("a number").number;
        let index = usize::try_from(number).expect("a place") - 1;
        let value = answering(number, quote);
        self.feed(account, vec![VectorDiff::Set { index, value }]);
    }

    /// Takes what `account` was asked for, with the answers owed.
    fn taken(&self, account: usize) -> Vec<(u64, bool, oneshot::Sender<QuoteAnswer>)> {
        std::mem::take(&mut *self.asked[account].lock().expect("one test"))
    }

    /// The numbers of the rows on `account`'s screen.
    fn on_screen(&mut self, account: usize) -> std::ops::RangeInclusive<u64> {
        let panel = self.panels[account].raw();
        let workspace = &self.workspace;
        let screen = self
            .cx
            .update(|_, cx| workspace.read(cx).lists.screen_of(panel));
        let (first, end) = screen.expect("it is laid out");
        first as u64 + 1..=end as u64
    }

    fn state(&mut self, account: usize, state: AccountState) {
        self.workspace.update(self.cx, |ws, cx| {
            ws.accounts[account].state = state;
            cx.notify();
        });
        self.draw();
    }

    fn act(&mut self, action: LoadReplied) {
        self.cx.dispatch_action(action);
        self.draw();
    }

    fn status(&mut self) -> Option<String> {
        let workspace = &self.workspace;
        self.cx.update(|_, cx| {
            let status = workspace.read(cx).status.as_ref();
            status.map(|status| status.text().to_string())
        })
    }

    /// Whether the palette offers `timeline::LoadReplied`.
    fn offered(&mut self) -> bool {
        let workspace = &self.workspace;
        self.cx.update(|_, cx| workspace.read(cx).replied_failed())
    }
}

/// The messages on screen are asked for one after another, each once, and
/// none that is off screen is.
#[gpui::test]
fn only_what_is_on_screen_is_asked_for_one_at_a_time(cx: &mut TestAppContext) {
    let mut w = Window::new(cx, 1);
    let screen = w.on_screen(0);
    assert!(
        *screen.start() > 1,
        "not every row is on screen: {screen:?}"
    );
    let mut asked = Vec::new();
    loop {
        let mut now = w.taken(0);
        let Some((number, pressed, done)) = now.pop() else {
            break;
        };
        assert!(now.is_empty(), "one request at a time");
        assert!(!pressed && !asked.contains(&number));
        asked.push(number);
        w.draw();
        assert!(w.taken(0).is_empty(), "the next waits for the answer");
        w.becomes(0, found(number));
        assert!(w.taken(0).is_empty(), "the next waits for the answer");
        let _heard = done.send(QuoteAnswer::Answered);
        w.cx.executor().advance_clock(Duration::from_secs(6));
        w.draw();
    }
    asked.sort_unstable();
    // The first row may be cut at the top, its quote with it.
    let first = *screen.start();
    let expected: Vec<u64> = (first..=*screen.end())
        .filter(|row| *row > first || asked.contains(row))
        .collect();
    assert_eq!(asked, expected, "every one on screen, and no other");
}

/// A message that has left the screen when its turn comes is not asked for;
/// those that came on screen meanwhile are.
#[gpui::test]
fn a_message_scrolled_away_is_not_asked_for(cx: &mut TestAppContext) {
    let mut w = Window::new(cx, 1);
    let before = w.on_screen(0);
    let mut first = w.taken(0);
    let (_, _, done) = first.pop().expect("the first is asked for at once");
    let panel = w.panels[0].raw();
    w.workspace.update(w.cx, |ws, cx| {
        let list = ws.lists.list(panel).expect("a list");
        list.scroll_to(ListOffset {
            item_ix: 30,
            offset_in_item: px(0.),
        });
        cx.notify();
    });
    w.draw();
    let after = w.on_screen(0);
    assert!(after.end() < before.start(), "{before:?} to {after:?}");
    let _heard = done.send(QuoteAnswer::Answered);
    w.cx.executor().advance_clock(Duration::from_secs(6));
    w.draw();
    let next = w.taken(0).pop().expect("the next is asked for").0;
    assert!(after.contains(&next), "{next} of {after:?}");
}

/// A profile whose workspace the window shows no more asks for nothing, not
/// even what waited for its turn, until it is shown again.
#[gpui::test]
fn a_workspace_that_steps_back_asks_for_nothing(cx: &mut TestAppContext) {
    let mut w = Window::new(cx, 1);
    let (_, _, done) = w.taken(0).pop().expect("the first is asked for");
    w.workspace.update_in(w.cx, Workspace::step_back);
    let _heard = done.send(QuoteAnswer::Answered);
    w.cx.executor().advance_clock(Duration::from_secs(20));
    w.cx.run_until_parked();
    assert!(w.taken(0).is_empty(), "nobody sees them");
    w.workspace.update_in(w.cx, Workspace::come_forward);
    w.draw();
    w.cx.executor().advance_clock(Duration::from_secs(6));
    w.draw();
    assert_eq!(w.taken(0).len(), 1);
}

/// An account that is offline asks for nothing until it is back.
#[gpui::test]
fn an_offline_account_waits(cx: &mut TestAppContext) {
    let mut w = Window::empty(cx, 1);
    w.state(0, AccountState::Offline);
    let rows = std::iter::once(answering(1, unasked(1))).collect();
    w.feed(0, vec![VectorDiff::Reset { values: rows }]);
    w.cx.executor().advance_clock(Duration::from_secs(20));
    w.draw();
    assert_eq!(w.taken(0).len(), 0, "it is offline");
    w.state(0, AccountState::Syncing);
    assert_eq!(w.taken(0).len(), 1);
}

/// The requests of two accounts made in one frame are at least a second
/// apart (D332).
#[gpui::test]
fn two_accounts_do_not_ask_together(cx: &mut TestAppContext) {
    let mut w = Window::empty(cx, 2);
    for account in 0..2 {
        let rows = std::iter::once(answering(1, unasked(1))).collect();
        w.feed_only(account, vec![VectorDiff::Reset { values: rows }]);
    }
    w.draw();
    // The answers owed, so that neither account takes another turn.
    let mut owed = Vec::new();
    let mut count = |w: &Window<'_>| {
        let mut asked = w.taken(0);
        asked.extend(w.taken(1));
        let count = asked.len();
        owed.extend(asked);
        count
    };
    assert_eq!(count(&w), 1, "one of the two at once");
    w.cx.executor().advance_clock(Duration::from_millis(999));
    w.draw();
    assert_eq!(count(&w), 0, "the other keeps its distance");
    w.cx.executor().advance_clock(Duration::from_secs(5));
    w.draw();
    assert_eq!(count(&w), 1);
}

/// *Try again* is there after a failure and nowhere else: as a button, by
/// key and in the palette. It asks at once.
#[gpui::test]
fn a_failure_can_be_tried_again(cx: &mut TestAppContext) {
    let mut w = Window::empty(cx, 1);
    let rows = [answering(1, found(1)), answering(2, failed(2))];
    w.feed(
        0,
        vec![VectorDiff::Reset {
            values: rows.into_iter().chain([message_row(3, false)]).collect(),
        }],
    );
    assert!(w.taken(0).is_empty(), "a failure waits for the user");
    let panel = w.panels[0].raw();
    let select = |w: &mut Window<'_>, key| {
        w.workspace.update(w.cx, |ws, cx| {
            ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(key));
            cx.notify();
        });
        w.draw();
    };
    for (key, why) in [
        (1, "Refused: the message did not fail to load"),
        (3, "Refused: the message is not a reply"),
    ] {
        select(&mut w, key);
        assert!(!w.offered());
        w.act(LoadReplied::default());
        assert_eq!(w.status().as_deref(), Some(why));
        assert!(w.taken(0).is_empty());
    }

    select(&mut w, 2);
    assert!(w.offered());
    w.cx.simulate_keystrokes("escape");
    select(&mut w, 2);
    w.cx.simulate_keystrokes("g l");
    w.draw();
    let mut asked = w.taken(0);
    let (number, pressed, done) = asked.pop().expect("the key asks");
    assert!((number, pressed) == (2, true) && asked.is_empty());
    let _heard = done.send(QuoteAnswer::Answered);
    w.draw();
    assert_eq!(w.status(), None);

    click(
        w.cx,
        Box::leak(format!("kyubi.panel.timeline.{panel}.row.2.quote.retry").into_boxed_str()),
    );
    w.draw();
    let (number, pressed, done) = w.taken(0).pop().expect("the button asks");
    assert_eq!((number, pressed), (2, true));
    // The account asks for another message just now, and this one waits.
    let _heard = done.send(QuoteAnswer::Waits);
    w.draw();
    assert_eq!(w.status(), None);
    w.act(LoadReplied::default());
    // It was found before the press reached the account.
    drop(w.taken(0));
    w.draw();
    assert_eq!(
        w.status().as_deref(),
        Some("Refused: there is nothing to load any more")
    );

    w.state(0, AccountState::Paused);
    assert!(!w.offered());
    w.act(LoadReplied::default());
    assert!(w.taken(0).is_empty(), "a paused account asks nobody");
}

/// A thread panel's replies are asked for like a timeline's.
#[gpui::test]
fn a_thread_panel_asks_too(cx: &mut TestAppContext) {
    let mut w = Window::empty(cx, 1);
    let thread = ThreadKey(7);
    w.workspace.update_in(w.cx, |ws, window, cx| {
        let event = ThreadEvent::Timeline {
            room: RoomKey(1),
            thread,
            diffs: vec![VectorDiff::Reset {
                values: std::iter::once(answering(5, unasked(5))).collect(),
            }],
        };
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, RoomKey(1), thread, window, cx);
        ws.threads.apply(0, event);
        cx.notify();
    });
    w.draw();
    let asked: Vec<u64> = w.taken(0).iter().map(|(number, ..)| *number).collect();
    assert_eq!(asked, [5]);
}

/// D1252: a quote is a box around the name and the words, no wider than
/// they are, which no sender's line has. A box that would be empty while
/// the device is asked is not drawn yet.
#[gpui::test]
fn a_quote_is_a_box_as_wide_as_what_it_says(cx: &mut TestAppContext) {
    let mut w = Window::empty(cx, 1);
    let long = ReplyPreview {
        text: Some(QuoteText::Said("what it says ".repeat(60))),
        ..found(3)
    };
    let rows = [answering(2, found(2)), answering(3, long)];
    w.feed(
        0,
        vec![VectorDiff::Reset {
            values: rows.into_iter().collect(),
        }],
    );
    w.draw();
    let panel = w.panels[0].raw();
    let raised = w
        .workspace
        .read_with(w.cx, |ws, _| ws.tokens.surface_raised);
    for row in [2, 3] {
        let mut part = |what: &str| {
            let name = format!("quote-{panel}-{row}{what}");
            w.cx.debug_bounds(name.leak()).expect("it is drawn")
        };
        let (line, field) = (part(""), part("-box"));
        let (name, words) = (part("-name"), part("-words"));
        assert!(field.left() < name.left() && name.right() <= words.left());
        assert!(words.right() < field.right(), "{words:?} in {field:?}");
        assert!(field.right() <= line.right(), "{field:?} in {line:?}");
        assert!(field.top() >= line.top() && field.bottom() <= line.bottom());
        let whole = field.size.width > line.size.width * 0.95;
        assert_eq!(whole, row == 3, "{field:?} in {line:?}");
        let selector = format!("quote-{panel}-{row}-box");
        assert!(painted_over(w.cx, selector.leak()).contains(&raised));
    }
}

/// D693: what a message replies to stands over its head on a line of its
/// own, with a curve from the middle of the replier's avatar up to it. The
/// avatar keeps its place beside the head, and the message's buttons keep
/// clear of the quote. A long name leaves room for the words.
#[gpui::test]
fn a_quote_stands_over_the_head_with_a_curve_from_the_avatar(cx: &mut TestAppContext) {
    let mut w = Window::empty(cx, 1);
    let long = ReplyPreview {
        sender_name: "Dave of the very long name ".repeat(20),
        text: Some(QuoteText::Said("what it says ".repeat(60))),
        ..found(3)
    };
    let rows = [
        message_row(1, false),
        answering(2, found(2)),
        answering(3, long),
    ];
    w.feed(
        0,
        vec![VectorDiff::Reset {
            values: rows.into_iter().collect(),
        }],
    );
    let panel = w.panels[0].raw();
    w.workspace.update(w.cx, |ws, cx| {
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(2));
        cx.notify();
    });
    w.draw();
    let find = |cx: &mut VisualTestContext, name: String| cx.debug_bounds(name.leak());
    let mut part = |name: String| find(w.cx, name).expect("it is drawn");
    let near = |a: gpui::Pixels, b: gpui::Pixels| (a - b).abs() <= px(1.);
    for row in [2, 3] {
        let quote = part(format!("quote-{panel}-{row}"));
        let curve = part(format!("quote-{panel}-{row}-curve"));
        let avatar = part(format!("row-{panel}-{row}-avatar"));
        let head = part(format!("row-{panel}-{row}-head"));
        assert!(quote.bottom() <= head.top(), "{quote:?} over {head:?}");
        assert!(near(quote.left(), head.left()));
        assert!(near(avatar.top(), head.top()), "{avatar:?} by {head:?}");
        assert!(near(curve.left(), avatar.center().x), "{curve:?}");
        assert!(near(curve.top(), quote.center().y), "{curve:?}");
        assert!(near(curve.bottom(), avatar.top()), "{curve:?}");
        assert!(curve.right() < quote.left() && curve.right() > avatar.right());
        let name = part(format!("quote-{panel}-{row}-name"));
        let words = part(format!("quote-{panel}-{row}-words"));
        assert!(name.right() <= words.left(), "{name:?} by {words:?}");
        if row == 3 {
            assert!(words.size.width > quote.size.width * 0.4, "{words:?}");
        }
        assert!(words.right() <= quote.right());
    }
    let buttons = part(format!("row-buttons-{panel}-2"));
    let quote = part(format!("quote-{panel}-2"));
    assert!(buttons.top() >= quote.bottom(), "{buttons:?}, {quote:?}");
    assert_eq!(find(w.cx, format!("quote-{panel}-1-curve")), None);
}
