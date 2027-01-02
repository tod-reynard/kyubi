// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of reading a room (`reading.rs`; D520, D521) with a fake
//! account: where a room opens and under which line, that no read receipt
//! goes out before the newest message was on screen, how a first unread
//! message that is not loaded is looked for, what coming back to a room
//! does, the buttons over the messages, and going back. The expected answers
//! come from the text of D520 and D521.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use eyeball_im::VectorDiff;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
use kyubi_core::inbox::removal::How;
use kyubi_core::layout::{Axis, OpenKind, PanelId, Side};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command, PageAnswer};
use kyubi_matrix::account::changes::What;
use kyubi_matrix::account::focused::FocusTarget;
use kyubi_matrix::account::links::{LinkCommand, LinkedEvent};
use kyubi_matrix::account::mark_read::{MarkRead, Marked, NotRead};
use kyubi_matrix::account::quiet::Shown as AskedIn;
use kyubi_matrix::account::receipts::ReceiptCommand;
use kyubi_matrix::account::rows::{
    QuoteShown, QuoteText, ReplyPreview, RoomKey, RowKey, TimelineRow,
};
use kyubi_matrix::account::threads::{ThreadEvent, ThreadKey};
use kyubi_matrix::account::unread::{ReadUpTo, ReceiptAnswer, ReceiptAt, UnreadCommand};
use kyubi_matrix::storage::AcctId;
use tokio::sync::oneshot;

use super::super::{PanelKind, Workspace};
use super::inbox::put_out;
use super::{change, feed, message_row, workspace};
use crate::a11y::Pressables;
use crate::accounts;
use crate::actions;
use crate::snapshot::ModelSnap;

/// What the fake account holds, and heard. Its events are numbered as their
/// rows.
#[derive(Default)]
struct Account {
    /// The event its receipt stands on.
    at: Option<u64>,
    /// The oldest row its timeline has loaded.
    oldest: u64,
    /// Whether it keeps the questions where its receipt stands.
    slow: bool,
    waiting: Vec<oneshot::Sender<ReceiptAnswer>>,
    /// The newest row of its timeline, where a test says it.
    newest: Option<u64>,
    /// The requests for older rows it has not answered.
    pages: Vec<oneshot::Sender<PageAnswer>>,
    /// What every reply answers.
    replied: Option<u64>,
    /// The panels' timelines it was asked about a reply in.
    asked_in: Vec<AskedIn>,
    heard: Vec<&'static str>,
    /// What it was asked to mark read and has not answered.
    marks: Vec<MarkRead>,
}

impl Account {
    fn place(&self, event: u64) -> LinkedEvent {
        if event < self.oldest {
            LinkedEvent::NotLoaded(event)
        } else {
            LinkedEvent::Row(RowKey(event))
        }
    }

    fn receipt(&self) -> ReceiptAnswer {
        let at = self.at.map_or(ReceiptAt::Never, |event| {
            ReceiptAt::Event(ReadUpTo {
                event,
                row: (event >= self.oldest).then_some(RowKey(event)),
            })
        });
        ReceiptAnswer {
            at,
            newest: self.newest.map(RowKey),
        }
    }
}

struct Fake {
    acct: AcctId,
    account: Mutex<Account>,
}

impl Fake {
    fn now(&self) -> MutexGuard<'_, Account> {
        self.account.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How many receipts went out since this was last asked.
    fn receipts(&self) -> usize {
        let heard = std::mem::take(&mut self.now().heard);
        heard.iter().filter(|h| **h == "read").count()
    }
}

impl AccountHandle for Fake {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut now = self.now();
        match command {
            Command::Unread(UnreadCommand::Receipt { done, .. }) => {
                now.heard.push("where");
                if now.slow {
                    now.waiting.push(done);
                } else {
                    let _answered = done.send(now.receipt());
                }
            }
            Command::Unread(UnreadCommand::Place { event, done, .. }) => {
                let _answered = done.send(Some(now.place(event)));
            }
            Command::Links(LinkCommand::Replied { done, shown, .. }) => {
                now.asked_in.push(shown);
                let to = now.replied.map(|event| now.place(event));
                let _answered = done.send(to);
            }
            Command::Paginate { done, .. } => now.pages.push(done),
            Command::MarkRead(mark) => {
                now.heard.push("mark");
                now.marks.push(mark);
            }
            Command::SendText { done, .. } => {
                let _answered = done.send(Ok(()));
            }
            // No test looks at typing notices.
            Command::Receipts(ReceiptCommand::Permitted(permit)) => {
                let acct = kyubi_core::key_pool::AcctId::new(self.acct.as_u128());
                let own = kyubi_core::send::receipt_check(permit, acct);
                if own.is_some_and(|own| own.kind() == kyubi_core::send::ReceiptKind::Read) {
                    now.heard.push("read");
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

type Shown<'a> = (Entity<Workspace>, &'a mut VisualTestContext, Arc<Fake>);

/// Room 1 open and focused in an active window, with messages `keys`, and
/// the account's receipt at `at`.
fn room(
    cx: &mut TestAppContext,
    keys: std::ops::RangeInclusive<u64>,
    at: Option<u64>,
) -> Shown<'_> {
    let rows = keys.clone().map(|k| message_row(k, false)).collect();
    room_with(cx, rows, *keys.start(), at)
}

fn room_with(
    cx: &mut TestAppContext,
    rows: Vec<TimelineRow>,
    oldest: u64,
    at: Option<u64>,
) -> Shown<'_> {
    let account = Account {
        at,
        oldest,
        ..Account::default()
    };
    let (workspace, cx, fake) = empty(cx, account);
    open(&workspace, cx, 1);
    let values = rows.into_iter().collect();
    feed(&workspace, cx, vec![VectorDiff::Reset { values }]);
    (workspace, cx, fake)
}

/// A workspace of `account` in an active window, with nothing open.
fn empty(cx: &mut TestAppContext, account: Account) -> Shown<'_> {
    let fake = Arc::new(Fake {
        acct: AcctId::new_random(),
        account: Mutex::new(account),
    });
    let handle: Arc<dyn AccountHandle> = Arc::<Fake>::clone(&fake);
    let (workspace, cx) = workspace(cx, handle);
    cx.update(|window, _| window.activate_window());
    (workspace, cx, fake)
}

fn open(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, room: u64) {
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(room), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
}

/// What a timeline panel shows of its reader.
#[derive(Debug, PartialEq, Eq)]
struct Look {
    /// The keys of the first and the last row on screen.
    screen: (u64, u64),
    /// The row under the line.
    line: Option<u64>,
    selected: Option<u64>,
}

fn look_at(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, panel: PanelId) -> Look {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let PanelKind::Timeline(account, room) = ws.panel_kind(panel) else {
            panic!("no timeline");
        };
        let rows = &ws.accounts[account].timelines[&room];
        let p = panel.raw();
        let (first, end) = ws.lists.screen_of(p).expect("laid out");
        Look {
            screen: (rows[first].key.0, rows[end - 1].key.0),
            line: ws.readers.line(p),
            selected: ws.timeline_ui.get(&p).and_then(|u| u.selected).map(|k| k.0),
        }
    })
}

fn focused(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelId {
    cx.update(|_, cx| workspace.read(cx).layout.focused_panel())
}

fn look(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Look {
    let panel = focused(workspace, cx);
    look_at(workspace, cx, panel)
}

fn status(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| workspace.read(cx).status.as_ref().map(ToString::to_string))
}

/// Where the focused panel draws its button `name`, if it does.
fn button(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    name: &str,
) -> Option<gpui::Bounds<gpui::Pixels>> {
    let p = focused(workspace, cx).raw();
    // The harness takes only literals that live as long as the program.
    let id: &'static str = Box::leak(format!("kyubi.panel.timeline.{p}.{name}").into_boxed_str());
    cx.debug_bounds(id)
}

/// The buttons the focused panel draws over its messages.
fn buttons(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<&'static str> {
    [
        "first_unread",
        "mark_read",
        "go_back",
        "next_mention",
        "newest",
    ]
    .into_iter()
    .filter(|name| button(workspace, cx, name).is_some())
    .collect()
}

fn press(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, name: &str) {
    let at = button(workspace, cx, name).expect("the button is drawn");
    cx.simulate_click(at.center(), Modifiers::default());
    cx.run_until_parked();
}

fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

fn arrive(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, rows: Vec<TimelineRow>) {
    let diffs = rows
        .into_iter()
        .map(|value| VectorDiff::PushBack { value })
        .collect();
    feed(workspace, cx, diffs);
}

/// Answers the request for older rows with `rows`, oldest first.
fn page(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    fake: &Fake,
    rows: std::ops::RangeInclusive<u64>,
    answer: PageAnswer,
) {
    let waits = {
        let mut now = fake.now();
        assert_eq!(now.pages.len(), 1, "one request at a time");
        if !rows.is_empty() {
            now.oldest = *rows.start();
        }
        now.pages.pop().expect("a request")
    };
    let diffs = rows
        .rev()
        .map(|k| VectorDiff::PushFront {
            value: message_row(k, false),
        })
        .collect();
    feed(workspace, cx, diffs);
    let _sent = waits.send(answer);
    cx.run_until_parked();
}

const LOADED: PageAnswer = PageAnswer::Loaded {
    reached_start: false,
};

fn mention(key: u64) -> TimelineRow {
    let mut row = message_row(key, false);
    row.mention = true;
    row
}

/// The first unread message is at the top, under the line, with nothing
/// selected, and nothing counts as read until the newest was on screen.
#[gpui::test]
fn a_room_opens_at_its_first_unread_message(cx: &mut TestAppContext) {
    let (workspace, cx, fake) = room(cx, 1..=80, Some(12));
    let shown = look(&workspace, cx);
    assert_eq!(
        (shown.screen.0, shown.line, shown.selected),
        (13, Some(13), None)
    );
    assert!(shown.screen.1 < 80);
    assert_eq!(buttons(&workspace, cx), ["newest"]);
    assert_eq!(fake.receipts(), 0);
    keys(cx, "escape shift-g");
    assert_eq!(look(&workspace, cx).screen.1, 80);
    assert_eq!(fake.receipts(), 1);
    assert_eq!(look(&workspace, cx).line, Some(13), "the line stays");
}

/// A room the account was removed from takes no receipt, whatever comes on
/// screen there (D438).
#[gpui::test]
fn a_room_one_is_out_of_takes_no_receipt(cx: &mut TestAppContext) {
    let (workspace, cx, fake) = room(cx, 1..=3, Some(3));
    arrive(&workspace, cx, vec![message_row(4, false)]);
    assert!(fake.receipts() > 0, "while the account is in the room");
    let entry = put_out::out(1, How::Removed, None, None);
    let told = AccountEvent::PutOut(vec![entry]);
    let values = eyeball_im::Vector::new();
    let unlisted = AccountEvent::Rooms(vec![VectorDiff::Reset { values }]);
    workspace.update(cx, |ws, cx| {
        ws.account_event(0, unlisted, cx);
        ws.account_event(0, told, cx);
    });
    cx.run_until_parked();
    arrive(&workspace, cx, vec![message_row(5, false)]);
    assert_eq!(look(&workspace, cx).screen.1, 5);
    assert_eq!(fake.receipts(), 0);
}

/// An answer from a timeline that holds rows the panel does not have yet
/// says nothing: they may be new. A window that comes back after a night
/// has the messages of the night that way.
#[gpui::test]
fn an_answer_ahead_of_the_rows_waits_for_them(cx: &mut TestAppContext) {
    let account = Account {
        at: Some(40),
        oldest: 1,
        newest: Some(90),
        ..Account::default()
    };
    let (workspace, cx, fake) = empty(cx, account);
    open(&workspace, cx, 1);
    let values = (1..=40).map(|k| message_row(k, false)).collect();
    feed(&workspace, cx, vec![VectorDiff::Reset { values }]);
    assert_eq!(look(&workspace, cx).screen.1, 40);
    let heard = std::mem::take(&mut fake.now().heard);
    assert_eq!(heard, ["where"], "asked once, and no receipt");

    let night = (41..=90).map(|k| message_row(k, false)).collect();
    arrive(&workspace, cx, night);
    let shown = look(&workspace, cx);
    assert_eq!((shown.screen.0, shown.line), (41, Some(41)));
    assert_eq!(fake.receipts(), 0);
}

/// Where all that is new fits the view, it ends at the newest message, which
/// is then read.
#[gpui::test]
fn what_fits_the_view_is_read_at_once(cx: &mut TestAppContext) {
    let (workspace, cx, fake) = room(cx, 1..=80, Some(78));
    let shown = look(&workspace, cx);
    assert_eq!((shown.screen.1, shown.line), (80, Some(79)));
    assert_eq!(buttons(&workspace, cx), Vec::<&str>::new());
    assert_eq!(fake.receipts(), 1);
}

/// With nothing new, or no receipt at all, a room opens at its newest
/// message without a line.
#[gpui::test]
fn a_room_with_nothing_new_opens_at_its_end(cx: &mut TestAppContext) {
    let (workspace, cx, fake) = room(cx, 1..=80, Some(80));
    let shown = look(&workspace, cx);
    assert_eq!((shown.screen.1, shown.line), (80, None));
    assert_eq!(fake.receipts(), 1);
    keys(cx, "escape g u");
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("No unread messages")
    );
}

#[gpui::test]
fn a_room_never_read_opens_at_its_end(cx: &mut TestAppContext) {
    let (workspace, cx, fake) = room(cx, 1..=80, None);
    let shown = look(&workspace, cx);
    assert_eq!((shown.screen.1, shown.line), (80, None));
    assert_eq!(fake.receipts(), 1);
}

/// What the account sent itself and changes of membership are not new.
#[gpui::test]
fn own_messages_and_notices_are_not_new(cx: &mut TestAppContext) {
    let mut rows: Vec<_> = (1..=80).map(|k| message_row(k, false)).collect();
    rows[40].own = true;
    rows[41].content = change("m.room.topic", What::Other);
    let (workspace, cx, _fake) = room_with(cx, rows, 1, Some(40));
    assert_eq!(look(&workspace, cx).line, Some(43));
}

/// No receipt goes out while the account has not said where the last one
/// stands, and the room opens there once it has.
#[gpui::test]
fn a_receipt_waits_for_the_answer(cx: &mut TestAppContext) {
    let account = Account {
        at: Some(12),
        oldest: 1,
        slow: true,
        ..Account::default()
    };
    let (workspace, cx, fake) = empty(cx, account);
    open(&workspace, cx, 1);
    let values = (1..=80).map(|k| message_row(k, false)).collect();
    feed(&workspace, cx, vec![VectorDiff::Reset { values }]);
    assert_eq!(look(&workspace, cx).screen.1, 80);
    assert_eq!(fake.receipts(), 0);
    let waiting = std::mem::take(&mut fake.now().waiting);
    assert_eq!(waiting.len(), 1, "asked once");
    for done in waiting {
        let _sent = done.send(fake.now().receipt());
    }
    cx.run_until_parked();
    assert_eq!(look(&workspace, cx).screen.0, 13);
    assert_eq!(fake.receipts(), 0);
}

/// A first unread message that is not loaded is looked for page by page.
/// Meanwhile the newest messages are shown and are not read.
#[gpui::test]
fn an_unread_mark_that_is_not_loaded_is_looked_for(cx: &mut TestAppContext) {
    let (workspace, cx, fake) = room(cx, 101..=180, Some(70));
    assert_eq!(look(&workspace, cx).screen.1, 180);
    assert_eq!(look(&workspace, cx).line, None);
    page(&workspace, cx, &fake, 81..=100, LOADED);
    assert_eq!(look(&workspace, cx).screen.1, 180);
    assert_eq!(fake.receipts(), 0);
    page(&workspace, cx, &fake, 61..=80, LOADED);
    let shown = look(&workspace, cx);
    assert_eq!((shown.screen.0, shown.line), (71, Some(71)));
    assert_eq!(fake.receipts(), 0);
}

/// The search ends at the start of the room, and at a page that failed: the
/// room stays at its newest message, which is read then, and a button leads
/// to the first unread one, in an event panel.
#[gpui::test]
fn a_mark_that_is_not_found_has_a_button(cx: &mut TestAppContext) {
    for end in [
        PageAnswer::Failed,
        PageAnswer::Loaded {
            reached_start: true,
        },
    ] {
        let mut app = cx.clone();
        let (workspace, cx, fake) = room(&mut app, 101..=180, Some(70));
        assert_eq!(buttons(&workspace, cx), Vec::<&str>::new());
        page(&workspace, cx, &fake, 81..=100, end);
        assert_eq!(look(&workspace, cx).screen.1, 180);
        assert_eq!(fake.receipts(), 1);
        assert_eq!(buttons(&workspace, cx), ["first_unread"]);
        press(&workspace, cx, "first_unread");
        let panel = focused(&workspace, cx);
        let kind = cx.update(|_, cx| workspace.read(cx).panel_kind(panel));
        assert!(
            matches!(kind, PanelKind::Event(0, RoomKey(1), _)),
            "{kind:?}"
        );
    }
}

/// Ten pages are asked for and no more.
#[gpui::test]
fn the_search_ends_after_ten_pages(cx: &mut TestAppContext) {
    let (workspace, cx, fake) = room(cx, 1001..=1080, Some(1));
    for n in 1..=10 {
        let first = 1001 - n * 20;
        page(&workspace, cx, &fake, first..=first + 19, LOADED);
    }
    assert!(fake.now().pages.is_empty());
    assert_eq!(buttons(&workspace, cx), ["first_unread"]);
    assert_eq!(fake.receipts(), 1);
}

/// Whoever selects something while the mark is looked for stays there. The
/// mark is still found when its row comes, and has its line then.
#[gpui::test]
fn acting_ends_the_search(cx: &mut TestAppContext) {
    let (workspace, cx, fake) = room(cx, 101..=180, Some(90));
    keys(cx, "escape k");
    let before = look(&workspace, cx);
    page(&workspace, cx, &fake, 81..=100, LOADED);
    let after = look(&workspace, cx);
    assert_eq!(after.screen, before.screen);
    assert_eq!(after.selected, before.selected);
    assert_eq!(after.line, Some(91));
    assert_eq!(buttons(&workspace, cx), ["first_unread"]);
    press(&workspace, cx, "first_unread");
    assert_eq!(look(&workspace, cx).screen.0, 91);
    assert_eq!(buttons(&workspace, cx), ["go_back", "newest"]);
}

/// The button `name` over the messages of panel `p`, pressed there.
fn press_in(cx: &mut VisualTestContext, p: PanelId, name: &str) {
    let id = format!("kyubi.panel.timeline.{}.{name}", p.raw());
    // The harness takes only literals that live as long as the program.
    let at = cx.debug_bounds(Box::leak(id.into_boxed_str()));
    let at = at.expect("the button is drawn");
    cx.simulate_click(at.center(), Modifiers::default());
    cx.run_until_parked();
}

/// A room read from further up can be marked read from the button beside the
/// one to the first unread message, or by key, in a panel without the focus
/// too. The view stays, nothing else is sent, and the two buttons go once
/// the receipts are out. Until then it is not asked for again.
#[gpui::test]
fn a_room_is_marked_read_from_its_messages(cx: &mut TestAppContext) {
    for (way, fails) in [
        ("press", false),
        ("beside", false),
        ("key", false),
        ("key", true),
    ] {
        let mut app = cx.clone();
        let (workspace, cx, fake) = room(&mut app, 101..=180, Some(90));
        keys(cx, "escape g g");
        page(&workspace, cx, &fake, 81..=100, LOADED);
        let panel = focused(&workspace, cx);
        let both = ["first_unread", "mark_read", "newest"];
        assert_eq!(buttons(&workspace, cx), both);
        if way == "beside" {
            workspace.update_in(cx, |ws, window, cx| {
                let beside = OpenKind::Beside(Axis::Horizontal, Side::After);
                ws.open_room(0, RoomKey(2), beside, window, cx);
            });
            cx.run_until_parked();
        }
        let before = look_at(&workspace, cx, panel);
        fake.now().heard.clear();
        if way == "key" {
            keys(cx, "g shift-u");
        } else {
            press_in(cx, panel, "mark_read");
        }
        assert_eq!(focused(&workspace, cx), panel);
        let marks = |fake: &Fake| fake.now().heard.iter().filter(|h| **h == "mark").count();
        assert_eq!(marks(&fake), 1, "{way}");
        keys(cx, "escape g shift-u");
        assert_eq!(marks(&fake), 1, "{way}");
        let said = status(&workspace, cx);
        assert_eq!(
            said.as_deref(),
            Some("Refused: the room is being marked read")
        );
        assert_eq!(buttons(&workspace, cx), both);

        let mark = fake.now().marks.pop().expect("a command");
        let [asked] = mark.rooms.as_slice() else {
            panic!("one room");
        };
        assert_eq!(asked.room, RoomKey(1));
        let read = if fails {
            Err(NotRead::Failed)
        } else {
            Ok(Vec::new())
        };
        let _answered = mark.done.send(Marked {
            room: asked.room,
            read,
        });
        drop(mark);
        cx.run_until_parked();
        assert_eq!(look_at(&workspace, cx, panel).screen, before.screen);
        let (said, left): (_, &[&str]) = if fails {
            ("One room could not be marked read", &both)
        } else {
            ("The room is marked read", &["newest"])
        };
        assert_eq!(status(&workspace, cx).as_deref(), Some(said));
        assert_eq!(buttons(&workspace, cx), left);
        assert_eq!(fake.receipts(), 0);
    }
}

/// A room marked read before the account said where its receipt stands
/// stays where it is when the answer is still the old one.
#[gpui::test]
fn a_room_marked_read_at_once_stays(cx: &mut TestAppContext) {
    let account = Account {
        at: Some(12),
        oldest: 1,
        slow: true,
        ..Account::default()
    };
    let (workspace, cx, fake) = empty(cx, account);
    open(&workspace, cx, 1);
    let values = (1..=80).map(|k| message_row(k, false)).collect();
    feed(&workspace, cx, vec![VectorDiff::Reset { values }]);
    let before = look(&workspace, cx);
    keys(cx, "escape g shift-u");
    let (asked, answer) = {
        let mut now = fake.now();
        now.slow = false;
        (std::mem::take(&mut now.waiting), now.receipt())
    };
    assert!(!asked.is_empty());
    for done in asked {
        let _answered = done.send(answer);
    }
    cx.run_until_parked();
    assert_eq!(look(&workspace, cx).screen, before.screen);
}

/// The window loses the focus, `new` arrives, and the user comes back with
/// the receipt at `at`.
fn away(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    fake: &Fake,
    at: u64,
    new: Vec<TimelineRow>,
) {
    cx.deactivate_window();
    cx.run_until_parked();
    arrive(workspace, cx, new);
    fake.now().at = Some(at);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
}

/// A look at another window keeps the line; what came meanwhile moves it.
#[gpui::test]
fn the_line_moves_only_when_something_is_new(cx: &mut TestAppContext) {
    let (workspace, cx, fake) = room(cx, 1..=80, Some(12));
    keys(cx, "escape shift-g");
    away(&workspace, cx, &fake, 80, Vec::new());
    assert_eq!(look(&workspace, cx).line, Some(13));
    let mut joined = message_row(81, false);
    joined.content = change("m.room.topic", What::Other);
    away(&workspace, cx, &fake, 80, vec![joined]);
    assert_eq!(look(&workspace, cx).line, Some(13));
    let new = vec![message_row(82, false), message_row(83, false)];
    away(&workspace, cx, &fake, 81, new);
    let shown = look(&workspace, cx);
    assert_eq!((shown.line, shown.screen.1), (Some(82), 83));
}

/// What arrives while the room is read gets no line.
#[gpui::test]
fn what_arrives_before_the_reader_has_no_line(cx: &mut TestAppContext) {
    let (workspace, cx, fake) = room(cx, 1..=80, Some(80));
    fake.receipts();
    arrive(&workspace, cx, vec![message_row(81, false)]);
    let shown = look(&workspace, cx);
    assert_eq!((shown.line, shown.screen.1), (None, 81));
    assert_eq!(fake.receipts(), 1);
}

/// A tab that was left at its newest message opens again when it comes to
/// the front; one left elsewhere keeps its place.
#[gpui::test]
fn a_tab_that_comes_back_opens_again_from_its_end(cx: &mut TestAppContext) {
    for left_at_end in [true, false] {
        let mut app = cx.clone();
        let (workspace, cx, fake) = room(&mut app, 1..=80, Some(80));
        if !left_at_end {
            keys(cx, "escape g g");
        }
        let panel = focused(&workspace, cx);
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(0, RoomKey(2), OpenKind::Target, window, cx);
            // Both as tabs of one group, room 2 in front.
            let there = ws.layout.focused_panel();
            let (from, into) = (ws.layout.group_of(there), ws.layout.group_of(panel));
            ws.edit(window, cx, |l| {
                l.merge(from.expect("its group"), into.expect("its group"))
            });
            ws.activate_panel(there.raw(), window, cx);
        });
        cx.run_until_parked();
        assert_ne!(focused(&workspace, cx), panel);
        assert!(!cx.update(|_, cx| workspace.read(cx).on_screen(panel)));
        arrive(
            &workspace,
            cx,
            (81..=160).map(|k| message_row(k, false)).collect(),
        );
        fake.receipts();
        cx.dispatch_action(actions::ActivatePanel { panel: panel.raw() });
        cx.run_until_parked();
        let shown = look(&workspace, cx);
        assert_eq!(shown.line, Some(81), "at the end: {left_at_end}");
        assert_eq!(shown.screen.0, if left_at_end { 81 } else { 1 });
        assert_eq!(fake.receipts(), 0);
    }
}

/// A panel that was on screen beside the focused one does not move.
#[gpui::test]
fn a_split_that_gets_the_focus_stays(cx: &mut TestAppContext) {
    let (workspace, cx, fake) = room(cx, 1..=80, Some(80));
    let panel = focused(&workspace, cx);
    workspace.update_in(cx, |ws, window, cx| {
        let beside = OpenKind::Beside(Axis::Horizontal, Side::After);
        ws.open_room(0, RoomKey(2), beside, window, cx);
    });
    cx.run_until_parked();
    fake.receipts();
    arrive(
        &workspace,
        cx,
        (81..=160).map(|k| message_row(k, false)).collect(),
    );
    assert_eq!(fake.receipts(), 0, "it has no focus");
    cx.dispatch_action(actions::ActivatePanel { panel: panel.raw() });
    cx.run_until_parked();
    let shown = look(&workspace, cx);
    assert_eq!((shown.line, shown.screen.1), (Some(81), 160));
    assert_eq!(buttons(&workspace, cx), ["first_unread"]);
}

/// Going to the first unread message slides there from below, and ends with
/// it exactly where it is without the slide (D1040).
#[gpui::test]
fn the_unread_mark_is_slid_to(cx: &mut TestAppContext) {
    let (workspace, cx, _fake) = room(cx, 1..=300, Some(12));
    let p = focused(&workspace, cx).raw();
    let list = workspace.read_with(cx, |ws, _| ws.lists.list(p).cloned());
    let list = list.expect("the panel's list");
    keys(cx, "escape");
    let mut ends = Vec::new();
    for less in [true, false] {
        // Down by a view and a half, by parts, so that the rows are drawn.
        for _ in 0..6 {
            let view = list.viewport_bounds();
            cx.simulate_event(gpui::ScrollEvent {
                position: view.center(),
                delta: gpui::ScrollDelta::Pixels(gpui::point(
                    gpui::Pixels::ZERO,
                    view.size.height * -0.25,
                )),
                ..gpui::ScrollEvent::default()
            });
            cx.run_until_parked();
        }
        assert!(look(&workspace, cx).screen.0 > 13, "past the mark");
        cx.update(|_, cx| crate::os_window::pretend_less_motion(less, cx));
        cx.executor().advance_clock(Duration::from_secs(1));
        keys(cx, "g u");
        let slid = super::smooth::frames(&workspace, cx);
        assert_eq!(slid > 5, !less, "{slid}");
        let top = list.logical_scroll_top();
        ends.push((top.item_ix, top.offset_in_item, look(&workspace, cx)));
    }
    assert_eq!(ends[0].2.selected, Some(13));
    assert_eq!(ends[0], ends[1]);
}

/// The arrow beside "First unread message" points to where that is: down in
/// a panel that was scrolled up when it came, and else up.
#[gpui::test]
fn the_first_unread_message_is_pointed_at(cx: &mut TestAppContext) {
    for up in [false, true] {
        let mut app = cx.clone();
        let (workspace, cx, fake) = room(&mut app, 1..=80, Some(80));
        keys(cx, if up { "escape g g" } else { "escape" });
        let panel = focused(&workspace, cx);
        workspace.update_in(cx, |ws, window, cx| {
            let beside = OpenKind::Beside(Axis::Horizontal, Side::After);
            ws.open_room(0, RoomKey(2), beside, window, cx);
        });
        cx.run_until_parked();
        let new = (81..=160).map(|k| message_row(k, false)).collect();
        arrive(&workspace, cx, new);
        fake.receipts();
        cx.dispatch_action(actions::ActivatePanel { panel: panel.raw() });
        cx.run_until_parked();
        assert_eq!(look(&workspace, cx).line, Some(81));
        let shown = buttons(&workspace, cx);
        assert_eq!(shown[0], "first_unread");
        assert_eq!(shown.contains(&"mark_read"), up);
        let below = cx.update(|_, cx| workspace.read(cx).line_below(panel.raw()));
        assert_eq!(below, up);
    }
}

/// The next mention is the first one below the view, and else the first of
/// all, until each was on screen.
#[gpui::test]
fn the_mentions_are_gone_through(cx: &mut TestAppContext) {
    let rows = (1..=300)
        .map(|k| match k {
            5 | 100 | 200 => mention(k),
            _ => message_row(k, false),
        })
        .collect();
    let (workspace, cx, _fake) = room_with(cx, rows, 1, Some(12));
    assert_eq!(buttons(&workspace, cx), ["next_mention", "newest"]);
    keys(cx, "escape g @");
    let shown = look(&workspace, cx);
    assert_eq!(shown.selected, Some(100), "not the one that was read");
    assert!((shown.screen.0..=shown.screen.1).contains(&100));
    press(&workspace, cx, "newest");
    assert_eq!(buttons(&workspace, cx), ["next_mention"]);
    press(&workspace, cx, "next_mention");
    assert_eq!(look(&workspace, cx).selected, Some(200));
    assert_eq!(buttons(&workspace, cx), ["newest"]);
    keys(cx, "g @");
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("No unread mentions")
    );
}

/// A message a button led to is drawn as selected while the composer has
/// the keys, or nothing would say which it is; one that was pressed or sent
/// past is not.
#[gpui::test]
fn a_message_gone_to_is_pointed_out(cx: &mut TestAppContext) {
    let mut rows: Vec<_> = (1..=300).map(|k| message_row(k, false)).collect();
    rows[199] = mention(200);
    let (workspace, cx, _fake) = room_with(cx, rows, 1, Some(12));
    let drawn = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(ModelSnap::Timeline {
                    selected,
                    selection_shown,
                    ..
                }) => selected.filter(|_| selection_shown),
                _ => None,
            }
        })
    };
    keys(cx, "i");
    assert_eq!(drawn(cx), None);
    press(&workspace, cx, "next_mention");
    assert_eq!(drawn(cx), Some(200));
    press(&workspace, cx, "newest");
    assert_eq!(drawn(cx), None);
}

/// The buttons leave whoever writes writing, and their keys work there.
#[gpui::test]
fn the_composer_keeps_the_keys(cx: &mut TestAppContext) {
    let mut rows: Vec<_> = (1..=300).map(|k| message_row(k, false)).collect();
    rows[199] = mention(200);
    let (workspace, cx, _fake) = room_with(cx, rows, 1, Some(12));
    keys(cx, "i");
    press(&workspace, cx, "next_mention");
    assert_eq!(look(&workspace, cx).selected, Some(200));
    let (newest, mention) = if cfg!(target_os = "macos") {
        ("ctrl-alt-end", "ctrl-alt-a")
    } else {
        ("alt-end", "alt-a")
    };
    keys(cx, newest);
    assert_eq!(look(&workspace, cx).screen.1, 300);
    keys(cx, mention);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("No unread mentions")
    );
    keys(cx, "x");
    let panel = focused(&workspace, cx).raw();
    let draft = cx.update(|_, cx| {
        let composer = &workspace.read(cx).composers[&panel];
        composer.read(cx).value().to_string()
    });
    assert_eq!(draft, "x");
}

fn reply(key: u64) -> TimelineRow {
    let mut row = message_row(key, false);
    row.reply = Some(Arc::new(ReplyPreview {
        shown: QuoteShown::Own,
        sender_name: "Hana".to_owned(),
        text: Some(QuoteText::Said("where is the kettle?".into())),
        ..ReplyPreview::default()
    }));
    row
}

/// A quote leads to its message also before that is loaded and where it
/// could not be, beside *Try again*, but not to one this account can't see.
#[gpui::test]
fn only_a_message_this_account_can_see_is_led_to(cx: &mut TestAppContext) {
    let shown = [
        QuoteShown::Own,
        QuoteShown::Loading,
        QuoteShown::Failed,
        QuoteShown::Refused,
    ];
    let rows = shown.iter().zip(1..).map(|(shown, key)| {
        let mut row = reply(key);
        row.reply = Some(Arc::new(ReplyPreview {
            shown: *shown,
            ..ReplyPreview::default()
        }));
        row
    });
    let (workspace, cx, _fake) = room_with(cx, rows.collect(), 1, Some(4));
    let panel = focused(&workspace, cx).raw();
    let drawn: Vec<String> = cx.update(|window, cx| {
        let drawn = Pressables::drawn(window, cx);
        drawn.iter().map(|d| d.id.to_string()).collect()
    });
    let quotes: Vec<&str> = drawn
        .iter()
        .filter_map(|id| id.strip_prefix(&format!("kyubi.panel.timeline.{panel}.row.")))
        .filter(|id| id.contains("quote"))
        .collect();
    assert_eq!(quotes, ["1.quote", "2.quote", "3.quote", "3.quote.retry"]);
}

/// A click on the quote over a reply goes to the message it answers, and
/// Back leads to the reply again, before any other panel. With no message to
/// go back to, it goes to the panel before.
#[gpui::test]
fn a_reply_leads_to_what_it_answers_and_back(cx: &mut TestAppContext) {
    let mut rows: Vec<_> = (1..=80).map(|k| message_row(k, false)).collect();
    rows[78] = reply(79);
    let account = Account {
        at: Some(80),
        oldest: 1,
        replied: Some(3),
        ..Account::default()
    };
    let (workspace, cx, _fake) = empty(cx, account);
    open(&workspace, cx, 2);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = focused(&workspace, cx);
    let values = rows.into_iter().collect();
    feed(&workspace, cx, vec![VectorDiff::Reset { values }]);
    let quote: &'static str = Box::leak(format!("quote-{}-79-box", panel.raw()).into_boxed_str());
    let at = cx.debug_bounds(quote).expect("the quote is drawn");
    cx.simulate_click(at.center(), Modifiers::default());
    cx.run_until_parked();
    let shown = look(&workspace, cx);
    assert_eq!(shown.selected, Some(3));
    assert!((shown.screen.0..=shown.screen.1).contains(&3));
    assert_eq!(buttons(&workspace, cx), ["go_back", "newest"]);
    press(&workspace, cx, "go_back");
    assert_eq!(focused(&workspace, cx), panel);
    let shown = look(&workspace, cx);
    assert_eq!(shown.selected, Some(79));
    assert!((shown.screen.0..=shown.screen.1).contains(&79));

    cx.dispatch_action(accounts::GoToReplied { row: Some(79) });
    cx.run_until_parked();
    assert_eq!(look(&workspace, cx).selected, Some(3));
    cx.dispatch_action(actions::JumpBack);
    cx.run_until_parked();
    assert_eq!(look(&workspace, cx).selected, Some(79));
    cx.dispatch_action(actions::JumpBack);
    cx.run_until_parked();
    assert_ne!(focused(&workspace, cx), panel, "the panel before");
}

/// In a thread panel and an event panel a click on the quote, or the key,
/// goes to the message the reply answers within the panel, which the
/// account is asked about, and points it out. One that is not there opens
/// in an event panel (D693).
#[gpui::test]
fn a_reply_leads_to_what_it_answers_in_threads_and_event_panels(cx: &mut TestAppContext) {
    for in_thread in [true, false] {
        let mut app = cx.clone();
        let (workspace, cx, fake) = room(&mut app, 1..=80, Some(80));
        fake.now().replied = Some(3);
        let mut rows: Vec<_> = (1..=80).map(|k| message_row(k, false)).collect();
        rows[78] = reply(79);
        let shown = workspace.update_in(cx, |ws, window, cx| {
            let from = ws.layout.focused_panel();
            if in_thread {
                let thread = ThreadKey(7);
                ws.open_thread(from, 0, RoomKey(1), thread, window, cx);
                let values = rows.into_iter().collect();
                let diffs = vec![VectorDiff::Reset { values }];
                let room = RoomKey(1);
                let event = ThreadEvent::Timeline {
                    room,
                    thread,
                    diffs,
                };
                ws.threads.apply(0, event);
                cx.notify();
                AskedIn::Thread(thread)
            } else {
                ws.open_focused(from, 0, RoomKey(1), FocusTarget::Link(79), window, cx);
                let PanelKind::Event(_, _, focus) = ws.panel_kind(ws.layout.focused_panel()) else {
                    panic!("no event panel");
                };
                ws.show_focused_rows(focus, 0, rows, Some(RowKey(79)));
                cx.notify();
                AskedIn::Event(focus)
            }
        });
        cx.run_until_parked();
        let panel = focused(&workspace, cx);
        let at = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let ws = workspace.read(cx);
                let list = match shown {
                    AskedIn::Event(focus) => ws.focused.list_of(focus),
                    _ => ws.threads.list_of(panel.raw()),
                };
                let selected = ws.message_row(None, None).ok().map(|found| found.row.0);
                let seen = list.and_then(|l| l.bounds_for_item(2)).is_some();
                (selected, seen)
            })
        };
        if in_thread {
            cx.simulate_keystrokes("g g shift-g");
        }
        cx.run_until_parked();
        let quote: &'static str =
            Box::leak(format!("quote-{}-79-box", panel.raw()).into_boxed_str());
        let drawn = cx.debug_bounds(quote).expect("the quote is drawn");
        cx.simulate_click(drawn.center(), Modifiers::default());
        cx.run_until_parked();
        assert_eq!(focused(&workspace, cx), panel);
        assert_eq!(at(cx), (Some(3), true));

        cx.dispatch_action(accounts::GoToReplied { row: Some(2) });
        cx.run_until_parked();
        assert_eq!(fake.now().asked_in, [shown, shown]);

        fake.now().oldest = 10;
        keys(cx, "k k");
        cx.dispatch_action(accounts::GoToReplied { row: Some(79) });
        cx.run_until_parked();
        let opened = focused(&workspace, cx);
        assert_ne!(opened, panel, "a panel of its own");
        let kind = cx.update(|_, cx| workspace.read(cx).panel_kind(opened));
        assert!(matches!(kind, PanelKind::Event(0, RoomKey(1), _)));
    }
}

/// Reaching the newest message forgets where the jumps were made from.
#[gpui::test]
fn the_newest_message_ends_the_way_back(cx: &mut TestAppContext) {
    let mut rows: Vec<_> = (1..=80).map(|k| message_row(k, false)).collect();
    rows[70] = reply(71);
    let (workspace, cx, fake) = room_with(cx, rows, 1, Some(80));
    fake.now().replied = Some(3);
    cx.dispatch_action(accounts::GoToReplied { row: Some(71) });
    cx.run_until_parked();
    assert_eq!(buttons(&workspace, cx), ["go_back", "newest"]);
    press(&workspace, cx, "newest");
    assert_eq!(buttons(&workspace, cx), Vec::<&str>::new());
}

/// A message sent from further up goes to the end, unless something new is
/// down there that was not on screen.
#[gpui::test]
fn sending_keeps_the_place_while_something_new_is_below(cx: &mut TestAppContext) {
    for (at, stays) in [(12, true), (80, false)] {
        let mut app = cx.clone();
        let (workspace, cx, _fake) = room(&mut app, 1..=80, Some(at));
        if !stays {
            keys(cx, "escape g g");
        }
        let before = look(&workspace, cx);
        assert!(before.screen.1 < 80);
        keys(cx, "i h i enter");
        let mut own = message_row(81, false);
        own.own = true;
        arrive(&workspace, cx, vec![own]);
        let after = look(&workspace, cx);
        if stays {
            assert_eq!(after.screen, before.screen);
        } else {
            assert_eq!(after.screen.1, 81);
        }
    }
}

/// A room that was opened for a message sends no receipt until it is there,
/// and opens as any other where it turns out not to be. A room that was
/// open before keeps its view.
#[gpui::test]
fn a_message_that_is_not_found_leaves_a_room_as_it_would_be(cx: &mut TestAppContext) {
    let account = Account {
        at: Some(12),
        oldest: 1,
        ..Account::default()
    };
    let (workspace, cx, fake) = empty(cx, account);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        ws.seek_message(0, RoomKey(1));
    });
    let values = (1..=80).map(|k| message_row(k, false)).collect();
    feed(&workspace, cx, vec![VectorDiff::Reset { values }]);
    assert_eq!(look(&workspace, cx).screen.1, 80);
    assert_eq!(fake.receipts(), 0, "the message is looked for");
    let lose = |cx: &mut VisualTestContext| {
        workspace.update(cx, |ws, cx| ws.message_lost(0, RoomKey(1), cx));
        cx.run_until_parked();
    };
    lose(cx);
    let shown = look(&workspace, cx);
    assert_eq!((shown.screen.0, shown.line), (13, Some(13)));
    assert_eq!(fake.receipts(), 0);

    keys(cx, "escape shift-g");
    assert_eq!(fake.receipts(), 1);
    fake.now().at = Some(80);
    let before = look(&workspace, cx);
    workspace.update(cx, |ws, _| ws.seek_message(0, RoomKey(1)));
    arrive(&workspace, cx, vec![message_row(81, false)]);
    assert_eq!(fake.receipts(), 0);
    lose(cx);
    let after = look(&workspace, cx);
    assert_eq!((after.screen.1, after.line), (81, Some(81)));
    assert!(after.screen.0 >= before.screen.0);
    assert_eq!(fake.receipts(), 1);
}

/// The line and the place outlast a timeline built again, whose rows have
/// new keys.
#[gpui::test]
fn the_line_follows_its_row_through_a_rebuild(cx: &mut TestAppContext) {
    let (workspace, cx, fake) = room(cx, 1..=80, Some(12));
    fake.now().at = Some(1012);
    fake.now().oldest = 1001;
    workspace.update(cx, |ws, cx| {
        ws.lists.rebuilt(0, RoomKey(1));
        ws.reader_page_lost(0, RoomKey(1), cx);
        let values = (1001..=1080).map(|k| message_row(k, false)).collect();
        let carried: Vec<_> = (1..=80).map(|k| (RowKey(k), RowKey(k + 1000))).collect();
        let diffs = vec![VectorDiff::Reset { values }];
        let batch = ws.accounts[0].apply_timeline(RoomKey(1), diffs, &carried);
        ws.timeline_batch(0, RoomKey(1), &batch, cx);
    });
    cx.run_until_parked();
    let shown = look(&workspace, cx);
    assert_eq!((shown.screen.0, shown.line), (1013, Some(1013)));
    assert_eq!(fake.receipts(), 0);
}

/// The palette over the room and away again is no look at another room: the
/// line stays, and what came meanwhile gets none.
#[gpui::test]
fn the_line_stays_while_something_lay_over_the_room(cx: &mut TestAppContext) {
    let (workspace, cx, fake) = room(cx, 1..=80, Some(12));
    keys(cx, "escape shift-g");
    cx.dispatch_action(actions::palette::Open);
    cx.run_until_parked();
    fake.now().at = Some(80);
    arrive(&workspace, cx, vec![message_row(81, false)]);
    cx.dispatch_action(actions::palette::Close);
    cx.run_until_parked();
    assert_eq!(look(&workspace, cx).line, Some(13));
}

/// Something a test does to the window.
type Step = fn(&Entity<Workspace>, &mut VisualTestContext);

/// Q383 (b): a message that comes while something lies over the panels is
/// not marked read before the user is back at them, and then it is, once.
#[gpui::test]
fn nothing_is_marked_read_behind_what_lies_over_the_panels(cx: &mut TestAppContext) {
    let (workspace, cx, fake) = room(cx, 1..=40, Some(40));
    let layers: [(&str, Step, Step); 7] = [
        (
            "the palette",
            |_, cx| cx.dispatch_action(actions::palette::Open),
            |_, cx| cx.dispatch_action(actions::palette::Close),
        ),
        (
            "a dialog",
            |_, cx| cx.dispatch_action(super::super::invites::actions::Open),
            |_, cx| cx.simulate_keystrokes("escape"),
        ),
        (
            "key hints",
            |_, cx| cx.dispatch_action(super::super::hints::actions::Start),
            |_, cx| cx.simulate_keystrokes("escape"),
        ),
        (
            "the question how long to mute",
            |_, cx| cx.dispatch_action(super::super::quiet::actions::Mute::default()),
            |_, cx| cx.simulate_keystrokes("escape"),
        ),
        (
            "the member list of a narrow panel",
            |_, cx| {
                cx.simulate_resize(size(px(480.), px(800.)));
                cx.run_until_parked();
                cx.dispatch_action(crate::workspace::members_actions::ToggleMembers);
            },
            |_, cx| cx.dispatch_action(crate::workspace::members_actions::ToggleMembers),
        ),
        (
            "the hints of a key sequence",
            |_, cx| {
                cx.simulate_keystrokes("escape g");
                cx.executor().advance_clock(Duration::from_secs(1));
            },
            |_, cx| cx.simulate_keystrokes("escape"),
        ),
        (
            "the profile switcher",
            |ws, cx| {
                ws.update(cx, |ws, cx| {
                    ws.cover(true);
                    cx.notify();
                });
            },
            |ws, cx| {
                ws.update(cx, |ws, cx| {
                    ws.cover(false);
                    cx.notify();
                });
            },
        ),
    ];
    for (row, (name, open, close)) in (41..).zip(layers) {
        open(&workspace, cx);
        cx.run_until_parked();
        fake.receipts();
        arrive(&workspace, cx, vec![message_row(row, false)]);
        assert_eq!(fake.receipts(), 0, "marked read behind {name}");
        close(&workspace, cx);
        cx.run_until_parked();
        assert_eq!(fake.receipts(), 1, "not marked read after {name}");
    }
}
