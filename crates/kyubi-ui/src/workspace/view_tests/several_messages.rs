// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of selecting several messages in a timeline and acting on
//! them (D1011): by mouse alone and by keys alone, what a menu beside the
//! ticks is about, what a new batch of rows leaves ticked, and each act:
//! one text or one address a message, one pin for all, and reactions,
//! reports and saved files as background tasks. Which rows a step ticks and
//! what a reaction does to each is the core's (`kyubi_core::ticks`), proved
//! there.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use eyeball_im::VectorDiff;
use gpui::{Entity, Modifiers, Pixels, Point, TestAppContext, VisualTestContext};
use kyubi_feature_api::host::HostRequest;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, SendError};
use kyubi_matrix::account::downloads::{FileKey, NotFetched, ReceivedFile};
use kyubi_matrix::account::links::{LinkCommand, Permalink, Through};
use kyubi_matrix::account::message_acts::MessagesAct;
use kyubi_matrix::account::moderation::{Failure, ModerationCommand, Stop};
use kyubi_matrix::account::pins::{PinChange, PinCommand};
use kyubi_matrix::account::rows::{
    FileKind, Reaction, RoomKey, RowKey, RowPool, Shield, TimelineRow, UserKey,
};
use kyubi_matrix::storage::AcctId;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::oneshot;

use super::super::Workspace;
use super::super::context_menu_tests::{bounds, click, drawn, entries, pick, right_click};
use super::media::file_row;
use super::moderation::press;
use super::rich::{draw, html_row, shown_with};
use crate::accounts::pooled_row;
use crate::palette::Listing;
use crate::snapshot::ModelSnap;

mod deleting;

/// An act on several messages under way: what the account was told, and how
/// it answers.
struct Run {
    act: MessagesAct,
    rows: Vec<u64>,
    confirmed: bool,
    stop: Stop,
    answers: UnboundedSender<(usize, Result<(), Failure>)>,
}

/// What the account was asked for.
#[derive(Default)]
struct Asked {
    runs: Vec<Run>,
    /// The rows pinned or unpinned, one entry for each command.
    pins: Vec<(bool, Vec<u64>)>,
    links: Vec<LinkCommand>,
    files: Vec<(FileKey, oneshot::Sender<Result<ReceivedFile, NotFetched>>)>,
    /// The rows reacted to one at a time.
    reactions: Vec<u64>,
    deletions: Vec<deleting::Deletion>,
    /// Whether it asks which account sends, as `writing.composer.confirm_send` has
    /// it do.
    asks: bool,
}

/// An account that takes each act and leaves its answers to the test.
struct Holding {
    acct: AcctId,
    asked: Arc<Mutex<Asked>>,
}

impl AccountHandle for Holding {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut asked = lock(&self.asked);
        let keys = |rows: Vec<RowKey>| rows.into_iter().map(|row| row.0).collect();
        match command {
            Command::Messages(command) => {
                if asked.asks
                    && matches!(command.act, MessagesAct::React { send_as, .. }
                        if send_as.confirmed_for != Some(self.acct))
                {
                    let _sent = command.done.send(Err(SendError::ConfirmSend));
                    return Ok(());
                }
                let _sent = command.done.send(Ok(()));
                asked.runs.push(Run {
                    act: command.act,
                    rows: keys(command.rows),
                    confirmed: command.confirmed,
                    stop: command.stop,
                    answers: command.answers,
                });
            }
            Command::Pins(PinCommand::Pin { rows, done, .. }) => {
                let _sent = done.send(Ok(PinChange::Changed));
                asked.pins.push((true, keys(rows)));
            }
            Command::Pins(PinCommand::Unpin { rows, done, .. }) => {
                let _sent = done.send(Ok(PinChange::Changed));
                asked.pins.push((false, keys(rows)));
            }
            Command::Links(command) => asked.links.push(command),
            Command::FetchFile { file, done, .. } => asked.files.push((file, done)),
            Command::Moderation(ModerationCommand::DeleteMessages {
                batch,
                stop,
                answers,
            }) => asked.deletions.push(deleting::Deletion {
                batch,
                stop,
                answers,
            }),
            Command::React { row, .. } => asked.reactions.push(row.0),
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().expect("nobody panicked")
}

struct Shown<'a> {
    workspace: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    panel: u64,
    asked: Arc<Mutex<Asked>>,
}

/// Message `key`, which reads "text `key`".
fn text(key: u64) -> TimelineRow {
    let body = format!("text {key}");
    html_row(key, &body, &format!("<p>{body}</p>"))
}

/// The same with the account's reaction "+" or another's.
fn reacted(key: u64, own: bool) -> TimelineRow {
    let mut row = text(key);
    row.reactions = vec![Reaction {
        key: "+".to_owned(),
        count: 1,
        own,
        image: None,
        people: Vec::new(),
    }];
    row
}

impl<'a> Shown<'a> {
    /// Room 1 with `rows`, the last selected and the keys on it.
    fn new(cx: &'a mut TestAppContext, rows: Vec<TimelineRow>) -> Self {
        let asked = Arc::<Mutex<Asked>>::default();
        let handle = Holding {
            acct: AcctId::new_random(),
            asked: Arc::clone(&asked),
        };
        let last = rows.last().expect("a message").key.0;
        let (workspace, cx, panel) = shown_with(cx, Arc::new(handle), rows, last);
        workspace.update_in(cx, Workspace::sync_focus);
        let mut shown = Self {
            workspace,
            cx,
            panel,
            asked,
        };
        shown.settle();
        shown
    }

    fn settle(&mut self) {
        for _ in 0..2 {
            draw(self.cx);
            self.cx.run_until_parked();
        }
    }

    fn keys(&mut self, keys: &str) {
        press(self.cx, keys);
        self.settle();
    }

    fn id(&self, row: u64) -> String {
        format!("kyubi.panel.timeline.{}.row.{row}", self.panel)
    }

    /// The middle of the box of message `row`.
    fn tick(&mut self, row: u64) -> Point<Pixels> {
        let id = format!("{}.tick", self.id(row));
        bounds(self.cx, &id).center()
    }

    /// A place of message `row` with no text and no control.
    fn beside(&mut self, row: u64) -> Point<Pixels> {
        let id = self.id(row);
        let at = self.cx.update(|window, cx| {
            let drawn = crate::a11y::Pressables::drawn(window, cx);
            let row = drawn.iter().find(|d| d.id == id);
            row.expect("the row is drawn").bounds
        });
        gpui::point(at.left() + at.size.width / 2., at.bottom() - gpui::px(2.))
    }

    fn click(&mut self, at: Point<Pixels>) {
        click(self.cx, at);
        self.settle();
    }

    /// Presses the bar's button `id`.
    fn bar(&mut self, id: &str) {
        let start = format!("kyubi.panel.timeline.{}.ticked", self.panel);
        let at = drawn(self.cx, &start, id);
        self.click(at);
    }

    /// The ticked messages and the selected one.
    fn ticked(&mut self) -> (Vec<u64>, Option<u64>) {
        let workspace = &self.workspace;
        self.cx.update(|_, cx| {
            let ws = workspace.read(cx);
            match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(ModelSnap::Timeline { rows, selected, .. }) => (
                    rows.iter().filter(|r| r.ticked).map(|r| r.key).collect(),
                    selected,
                ),
                _ => panic!("the timeline has the keys"),
            }
        })
    }

    fn rows(&mut self) -> Vec<u64> {
        self.ticked().0
    }

    fn entries(&mut self) -> Vec<&'static str> {
        entries(&self.workspace, self.cx)
    }

    /// What a module's action asks the window for.
    fn module(&mut self, request: HostRequest) {
        let panel = self.panel;
        let taken = self.workspace.update_in(self.cx, |ws, window, cx| {
            ws.host_request(request, panel, window, cx)
        });
        taken.expect("the request is taken");
        self.settle();
    }

    fn react(&mut self, key: &str) {
        let (panel, key) = (self.panel, key.to_owned());
        self.workspace.update_in(self.cx, |ws, window, cx| {
            let at = ws.messages_in(panel).expect("a room or a thread");
            ws.react_to_ticked(at, key, window, cx);
        });
        self.settle();
    }

    /// The tasks as `state: done of steps`.
    fn tasks(&mut self) -> Vec<String> {
        let snap = self.workspace.read_with(self.cx, |ws, _| ws.tasks_snap());
        let line = |task: &super::super::tasks::TaskSnap| {
            format!("{}: {} of {}", task.state, task.done, task.steps)
        };
        snap.tasks.iter().map(line).collect()
    }

    /// The account answers for step `at` of run `run`.
    fn answers(&mut self, run: usize, at: usize, answer: Result<(), Failure>) {
        let sent = lock(&self.asked).runs[run].answers.send((at, answer));
        sent.expect("somebody listens");
        self.settle();
    }

    /// What a screen reader is given of a new frame.
    fn tree(&mut self) -> String {
        draw(self.cx);
        self.cx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("a frame is drawn")
    }

    fn clipboard(&mut self) -> Option<String> {
        self.cx.read_from_clipboard()?.text()
    }
}

/// The mouse alone: a click on the box in the margin ticks a message, one
/// beside its text selects it and leaves the ticks, `shift` takes in what
/// lies between, and the bar copies them all and takes the ticks off.
#[gpui::test]
fn messages_are_ticked_by_mouse(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx, (1..=5).map(text).collect());
    let (at, last) = (w.tick(2), w.tick(5));
    w.click(at);
    assert_eq!(w.rows(), [2]);
    assert_eq!(w.tick(5), last, "no row moves when the bar comes");
    let at = w.beside(4);
    w.click(at);
    assert_eq!(w.ticked(), (vec![2], Some(4)), "a click leaves the ticks");
    let at = w.tick(4);
    w.click(at);
    assert_eq!(w.rows(), [2, 4]);
    w.click(at);
    assert_eq!(w.rows(), [2]);
    // From the row that was chosen last, on the box.
    let (from, to) = (w.tick(3), w.tick(5));
    w.click(from);
    w.cx.simulate_click(to, Modifiers::shift());
    w.settle();
    assert_eq!(w.rows(), [2, 3, 4, 5]);
    w.bar(".copy");
    let copied = w.clipboard().expect("a copy");
    let lines: Vec<&str> = copied.lines().filter(|l| l.starts_with("text")).collect();
    assert_eq!(lines, ["text 2", "text 3", "text 4", "text 5"], "{copied}");
    assert!(copied.contains("Carol"), "each is under its sender");
    w.bar(".clear");
    assert_eq!(w.rows(), Vec::<u64>::new());
    w.bar_is_gone();
}

/// A folder of its own, taken away with what is in it.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let name = format!("kyubi-several-{}", AcctId::new_random());
        let folder = Self(std::env::temp_dir().join(name));
        std::fs::create_dir(&folder.0).expect("a folder");
        folder
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _gone = std::fs::remove_dir_all(&self.0);
    }
}

impl Shown<'_> {
    fn bar_is_gone(&mut self) {
        let start = format!("kyubi.panel.timeline.{}.ticked", self.panel);
        self.cx.update(|window, cx| {
            let drawn = crate::a11y::Pressables::drawn(window, cx);
            assert!(!drawn.iter().any(|d| d.id.starts_with(&start)));
        });
    }
}

/// D1401: a message's box stands in the middle of the message, of one line
/// or several, with a head or without, in the usual look and on cards. Where
/// that is out of sight, as in a message higher than the panel, it stands at
/// the nearest place where it is seen whole.
#[gpui::test]
fn a_messages_box_is_in_its_middle(cx: &mut TestAppContext) {
    use super::super::stage_tests::Config;
    use crate::settings::SettingsGlobal;

    for cards in [false, true] {
        let config = Config::new(&[]);
        let look = format!(r#"{{ "appearance.shape.message_cards": {cards} }}"#);
        config.write("settings.jsonc", &look);
        let settings = config.load();
        cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
        let long = |key: u64, lines: usize| {
            let body = vec!["line"; lines].join("<br>");
            html_row(key, "line", &format!("<p>{body}</p>"))
        };
        let mut w = Shown::new(cx, vec![long(1, 120), text(2), long(3, 6), text(4)]);
        w.workspace.update_in(w.cx, Workspace::apply_appearance);
        w.keys("x");
        let (panel, mut whole) = (w.panel, 0);
        let list = bounds(w.cx, &format!("rows-{panel}"));
        for row in 1..=4 {
            let frame = bounds(w.cx, &format!("row-{panel}-{row}-frame"));
            let id = format!("{}.tick.box", w.id(row));
            let square = bounds(w.cx, &id);
            let case = format!("cards {cards}, row {row}: {square:?} in {frame:?}, {list:?}");
            assert!(square.top() >= list.top(), "{case}: in sight");
            assert!(square.bottom() <= list.bottom(), "{case}: in sight");
            assert!(square.top() >= frame.top(), "{case}: beside its message");
            assert!(
                square.bottom() <= frame.bottom(),
                "{case}: beside its message"
            );
            let off = f32::from(square.center().y - frame.center().y).abs();
            if row == 1 {
                assert!(off > 100., "{case}: its middle is out of sight");
            } else {
                assert!(off <= 1., "{case}: in the middle");
                whole += 1;
            }
        }
        assert_eq!(whole, 3);
    }
}

/// The keys alone: `x` ticks, `shift` with a step takes in the next, one key
/// ticks all, `y` copies what is ticked and `escape` takes the ticks off
/// before it does anything else.
#[gpui::test]
fn messages_are_ticked_by_key(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx, (1..=4).map(text).collect());
    w.keys("x");
    assert_eq!(w.ticked(), (vec![4], Some(4)));
    w.keys("k k x");
    assert_eq!(w.ticked(), (vec![2, 4], Some(2)));
    w.keys("k");
    w.keys("y");
    let copied = w.clipboard().expect("a copy");
    assert!(copied.contains("text 2") && copied.contains("text 4"));
    assert!(!copied.contains("text 1"), "the selected one has no tick");
    w.keys("escape");
    assert_eq!(w.ticked(), (vec![], Some(1)), "the selection stays");
    w.keys("y");
    assert_eq!(w.clipboard().as_deref(), Some("text 1"), "one as it is");
    w.keys("shift-j shift-j");
    assert_eq!(w.ticked(), (vec![1, 2, 3], Some(3)));
    w.keys("shift-k");
    assert_eq!(w.ticked(), (vec![1, 2], Some(2)));
    w.keys("secondary-a");
    assert_eq!(w.rows(), [1, 2, 3, 4]);
    w.keys("secondary-a");
    assert_eq!(w.rows(), Vec::<u64>::new());
}

/// A right click on a message without a tick is about it alone and leaves
/// the ticks; on a ticked one it is about all, says how many, and has no
/// entry about one message.
#[gpui::test]
fn a_menu_beside_the_ticks_is_about_its_message(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx, (1..=4).map(text).collect());
    for row in [1, 2] {
        let at = w.tick(row);
        w.click(at);
    }
    let alone = w.beside(4);
    right_click(w.cx, alone);
    assert!(w.entries().contains(&"reply"));
    pick(w.cx, "copy");
    w.settle();
    assert_eq!(w.clipboard().as_deref(), Some("text 4"));
    assert_eq!(w.rows(), [1, 2]);
    let ticked = w.beside(2);
    right_click(w.cx, ticked);
    let entries = w.entries();
    assert!(!entries.contains(&"reply"), "{entries:?}");
    assert!(entries.contains(&"copy"), "{entries:?}");
    pick(w.cx, "copy");
    w.settle();
    let copied = w.clipboard().expect("a copy");
    assert!(copied.contains("text 1") && copied.contains("text 2"));
    assert_eq!(w.rows(), [1, 2], "a copy leaves the ticks");
}

/// "More" on the bar opens the menu of all the ticked messages, there and
/// not at a message, and where no message is selected too.
#[gpui::test]
fn more_is_the_menu_of_the_ticked(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx, (1..=4).map(text).collect());
    w.keys("secondary-a");
    let panel = w.panel;
    w.workspace.update(w.cx, |ws, cx| {
        let ui = ws.timeline_ui.get_mut(&panel).expect("the timeline");
        ui.selected = None;
        cx.notify();
    });
    w.settle();
    assert_eq!(w.ticked(), (vec![1, 2, 3, 4], None));
    let first = w.tick(1);
    w.bar(".more");
    let entries = w.entries();
    assert!(entries.contains(&"copy"), "{entries:?}");
    assert!(!entries.contains(&"reply"), "{entries:?}");
    let menu = bounds(w.cx, "context-menu");
    assert!(menu.top() < first.y, "{menu:?} opens at the bar");
}

/// The bar stays one line in a narrow panel: the last acts leave it, and
/// "More" has them still.
#[gpui::test]
fn a_narrow_bar_leaves_acts_out(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx, (1..=4).map(text).collect());
    w.keys("space");
    let acts = |w: &mut Shown<'_>, width: f32| {
        w.cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(700.)));
        w.settle();
        let start = format!("kyubi.panel.timeline.{}.ticked.", w.panel);
        w.cx.update(|window, cx| {
            let drawn = crate::a11y::Pressables::drawn(window, cx);
            let ids = drawn.iter().filter_map(|d| d.id.strip_prefix(&start));
            ids.map(str::to_owned).collect::<Vec<_>>()
        })
    };
    let wide = acts(&mut w, 1200.);
    assert_eq!(wide, ["all", "clear", "react", "forward", "copy", "more"]);
    let narrow = acts(&mut w, 380.);
    assert_eq!(narrow, ["all", "clear", "react", "forward", "more"]);
    w.bar(".more");
    assert!(w.entries().contains(&"copy"));
}

/// A message that is gone from a new batch loses its tick, the others keep
/// theirs, and an act with none left says so instead of taking the selected
/// message.
#[gpui::test]
fn a_message_that_is_gone_loses_its_tick(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx, (1..=4).map(text).collect());
    w.keys("x k x");
    assert_eq!(w.rows(), [3, 4]);
    let remove = |w: &mut Shown<'_>, index: usize| {
        w.workspace.update(w.cx, |ws, cx| {
            let diffs = vec![VectorDiff::Remove { index }];
            let batch = ws.accounts[0].apply_timeline(RoomKey(1), diffs, &[]);
            ws.timeline_batch(0, RoomKey(1), &batch, cx);
            cx.notify();
        });
        w.settle();
    };
    remove(&mut w, 2);
    assert_eq!(w.rows(), [4]);
    w.keys("y");
    let before = w.clipboard();
    assert_eq!(before.as_deref(), Some("text 4"));
    remove(&mut w, 2);
    assert_eq!(w.rows(), Vec::<u64>::new());
}

/// The ticked message goes while the menu about it is open: a quick
/// reaction, which asks nothing, does not go to the selected one instead
/// (B1421).
#[gpui::test]
fn a_menu_of_messages_that_are_gone_does_nothing(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx, (1..=4).map(text).collect());
    w.keys("k x j");
    assert_eq!(w.ticked(), (vec![3], Some(4)));
    w.cx.dispatch_action(crate::workspace::context_menu_actions::Open::default());
    w.settle();
    assert!(w.entries().contains(&"copy"));
    w.workspace.update(w.cx, |ws, cx| {
        let diffs = vec![VectorDiff::Remove { index: 2 }];
        let batch = ws.accounts[0].apply_timeline(RoomKey(1), diffs, &[]);
        ws.timeline_batch(0, RoomKey(1), &batch, cx);
        cx.notify();
    });
    w.settle();
    assert_eq!(w.ticked(), (vec![], Some(4)));
    w.keys("up left left left enter");
    let asked = lock(&w.asked);
    assert!(asked.reactions.is_empty() && asked.runs.is_empty());
}

/// Several are pinned with one request, those that are pinned already left
/// out, and unpinned likewise. Links are copied one a line, in the room's
/// order. Forwarding asks for the rooms.
#[gpui::test]
fn several_are_pinned_linked_and_forwarded(cx: &mut TestAppContext) {
    let mut pinned = text(2);
    pinned.pinned = true;
    let mut w = Shown::new(cx, vec![text(1), pinned, text(3)]);
    w.keys("secondary-a");
    w.module(HostRequest::PinSelected);
    w.module(HostRequest::UnpinSelected);
    assert_eq!(lock(&w.asked).pins, [(true, vec![1, 3]), (false, vec![2])]);
    assert_eq!(w.rows(), [1, 2, 3]);

    let at = w.beside(1);
    right_click(w.cx, at);
    pick(w.cx, "link");
    w.settle();
    let links = std::mem::take(&mut lock(&w.asked).links);
    let mut asked = Vec::new();
    for link in links.into_iter().rev() {
        let LinkCommand::Permalink { row, done, .. } = link else {
            panic!("only links are asked for");
        };
        asked.push(row.0);
        let _sent = done.send(Ok(Permalink {
            link: format!("https://example.org/{}", row.0),
            through: Through::Servers,
        }));
    }
    assert_eq!(asked, [3, 2, 1]);
    w.settle();
    assert_eq!(
        w.clipboard().as_deref(),
        Some("https://example.org/1\nhttps://example.org/2\nhttps://example.org/3")
    );

    w.bar(".forward");
    let listing = w.workspace.read_with(w.cx, |ws, cx| {
        ws.palette
            .as_ref()
            .map(|palette| palette.read(cx).listing())
    });
    assert!(listing == Some(Listing::Forward));
}

/// Where one of several links names the user's own server alone, nothing is
/// copied before the yes, whichever it is: the room's members can become known
/// between two answers (D1320).
#[gpui::test]
fn several_links_ask_where_one_of_them_has_to(cx: &mut TestAppContext) {
    for own in [1, 3] {
        let mut w = Shown::new(cx, vec![text(1), text(2), text(3)]);
        let before = gpui::ClipboardItem::new_string("before".to_owned());
        w.cx.write_to_clipboard(before);
        w.keys("secondary-a");
        let at = w.beside(1);
        right_click(w.cx, at);
        pick(w.cx, "link");
        w.settle();
        let links = std::mem::take(&mut lock(&w.asked).links);
        for link in links {
            let LinkCommand::Permalink { row, done, .. } = link else {
                panic!("only links are asked for");
            };
            let _sent = done.send(Ok(Permalink {
                link: format!("https://example.org/{}", row.0),
                through: if row.0 == own {
                    Through::OwnOnly
                } else {
                    Through::Servers
                },
            }));
        }
        w.settle();
        let all = "https://example.org/1\nhttps://example.org/2\nhttps://example.org/3";
        assert_eq!(w.clipboard().as_deref(), Some("before"), "{own}");
        w.cx.dispatch_action(super::super::link_opener::actions::Confirm);
        w.settle();
        assert_eq!(w.clipboard().as_deref(), Some(all), "{own}");
    }
}

/// A reaction goes to the messages that lack it, and is taken back once all
/// have it. It is one background task that pauses and is cancelled, and
/// trying again is about the rest alone.
#[gpui::test]
fn a_reaction_to_several_is_a_task(cx: &mut TestAppContext) {
    let rows = vec![reacted(1, true), reacted(2, false), text(3), text(4)];
    let mut w = Shown::new(cx, rows);
    w.keys("secondary-a");
    w.react("+");
    {
        let asked = lock(&w.asked);
        let run = &asked.runs[0];
        assert_eq!(
            (run.rows.as_slice(), run.confirmed),
            ([2, 3, 4].as_slice(), false)
        );
        assert!(matches!(&run.act, MessagesAct::React { key, adds: true, .. } if key == "+"));
        assert!(asked.reactions.is_empty(), "nothing goes the way of one");
    }
    assert_eq!(w.tasks(), ["running: 0 of 3"]);
    w.answers(0, 0, Ok(()));
    w.keys("secondary-shift-b");
    w.keys("j p");
    assert_eq!(w.tasks(), ["paused: 1 of 3"]);
    w.keys("p x");
    assert!(lock(&w.asked).runs[0].stop.asked());
    w.answers(0, 1, Err(Failure::Stopped));
    w.answers(0, 2, Err(Failure::Stopped));
    lock(&w.asked).runs.clear();
    w.settle();
    assert_eq!(w.tasks(), ["cancelled: 1 of 3"]);
    w.keys("r");
    assert_eq!(lock(&w.asked).runs[0].rows, [3, 4]);

    // The rows as the reactions left them.
    lock(&w.asked).runs.clear();
    w.workspace.update(w.cx, |ws, cx| {
        let values = (1..=4).map(|key| reacted(key, true)).collect();
        let batch =
            ws.accounts[0].apply_timeline(RoomKey(1), vec![VectorDiff::Reset { values }], &[]);
        ws.timeline_batch(0, RoomKey(1), &batch, cx);
    });
    w.settle();
    w.react("+");
    let asked = lock(&w.asked);
    let run = asked.runs.last().expect("a task");
    assert_eq!(run.rows, [1, 2, 3, 4]);
    assert!(matches!(run.act, MessagesAct::React { adds: false, .. }));
}

/// The bar's button and `r` open the picker for all the ticked messages,
/// The quick reactions at the top of the menu of the ticked messages, and
/// their keys, go to all of those; the menu of another message, opened with
/// the pointer, keeps to that one (D515).
#[gpui::test]
fn quick_reactions_go_to_the_ticked(cx: &mut TestAppContext) {
    use crate::workspace::context_menu_actions as menu;
    const THUMB: &str = "\u{1f44d}";
    let liked = |key| {
        let mut row = reacted(key, true);
        row.reactions[0].key = THUMB.to_owned();
        row
    };
    let mut w = Shown::new(cx, vec![liked(1), text(2), liked(3)]);
    let marked = |w: &mut Shown<'_>| {
        let shown = w.workspace.update(w.cx, |ws, cx| {
            let menu = ws.menu.as_ref().expect("a menu");
            menu.read(cx).quick_shown().0
        });
        shown
            .into_iter()
            .find(|(key, _)| key == THUMB)
            .expect("it")
            .1
    };
    let runs = |w: &Shown<'_>| {
        let asked = lock(&w.asked);
        let runs = asked.runs.iter().map(|run| {
            let MessagesAct::React { key, adds, .. } = &run.act else {
                panic!("a reaction");
            };
            (run.rows.clone(), key.clone(), *adds)
        });
        runs.collect::<Vec<_>>()
    };
    w.keys("x");
    w.cx.dispatch_action(menu::Open::default());
    w.settle();
    assert!(marked(&mut w), "a press takes it back");
    w.keys("escape k x");
    assert_eq!(w.rows(), [2, 3]);
    w.cx.dispatch_action(menu::Open::default());
    w.settle();
    assert!(!marked(&mut w), "one of them lacks it");
    w.keys("up left left left enter");
    assert_eq!(runs(&w), [(vec![2], THUMB.to_owned(), true)]);

    let at = w.beside(1);
    right_click(w.cx, at);
    w.settle();
    assert!(marked(&mut w), "it is about the first alone");
    w.keys("up left left left enter");
    assert_eq!(lock(&w.asked).reactions, [1]);
    assert_eq!(w.rows(), [2, 3], "and leaves the ticks");

    w.workspace.update(w.cx, |ws, cx| {
        let settings = super::custom_emoji::quick_settings(&["tada"], 0);
        ws.features.watch(0, RoomKey(1));
        ws.account_event(0, settings, cx);
    });
    w.settle();
    w.cx.dispatch_action(crate::accounts::QuickReact { nth: 1 });
    w.settle();
    let last = runs(&w).pop().expect("a second");
    assert_eq!((last.0, last.2), (vec![2, 3], true));
}

/// and what is picked goes to them.
#[gpui::test]
fn the_picker_reacts_to_the_ticked(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx, (1..=3).map(text).collect());
    w.keys("x k x");
    w.bar(".react");
    w.keys("escape");
    assert!(lock(&w.asked).runs.is_empty());
    assert_eq!(w.rows(), [2, 3], "the picker's `escape` is its own");
    w.keys("r");
    w.cx.simulate_input("tada");
    w.settle();
    w.keys("enter");
    let asked = lock(&w.asked);
    assert_eq!(asked.runs[0].rows, [2, 3]);
    assert!(matches!(&asked.runs[0].act, MessagesAct::React { key, .. } if key == "\u{1f389}"));
}

/// One of them decrypted with another account's keys: the user is asked
/// once for all, and nothing goes out before.
#[gpui::test]
fn a_pooled_message_among_them_asks_once(cx: &mut TestAppContext) {
    let mut pooled = text(2);
    pooled.pool = Some(RowPool::Shown {
        by: AcctId::new_random(),
        room: RoomKey(1),
        shield: Shield::None,
    });
    let mut w = Shown::new(cx, vec![text(1), pooled, text(3)]);
    w.keys("secondary-a");
    w.react("+");
    assert!(lock(&w.asked).runs.is_empty(), "the user is asked first");
    w.cx.dispatch_action(pooled_row::Continue);
    w.settle();
    let asked = lock(&w.asked);
    let run = asked.runs.last().expect("it goes on");
    assert_eq!(
        (run.rows.as_slice(), run.confirmed),
        ([1, 2, 3].as_slice(), true)
    );
}

/// The question about messages that two other accounts' keys decrypted names
/// both, and offers to open the room as neither.
#[gpui::test]
fn the_question_names_every_account(cx: &mut TestAppContext) {
    let by = |key| {
        let mut row = text(key);
        row.pool = Some(RowPool::Shown {
            by: AcctId::new_random(),
            room: RoomKey(1),
            shield: Shield::None,
        });
        row
    };
    let mut w = Shown::new(cx, vec![by(1), by(2), by(3)]);
    w.workspace.update(w.cx, |ws, _| {
        for (n, order) in [(0, 1), (1, 2)] {
            let RowPool::Shown { by, .. } = ws.accounts[0].timelines[&RoomKey(1)][n]
                .pool
                .expect("a pooled row")
            else {
                panic!("it is shown");
            };
            let handle = Arc::new(super::rich::Quiet { acct: by });
            ws.accounts.push(super::model(handle, order));
        }
    });
    w.keys("secondary-a");
    w.react("+");
    let tree = w.tree();
    assert!(
        tree.contains("keys from Account 2, Account 3 and another account?"),
        "{tree}"
    );
    assert!(!tree.contains("Open as"), "it is open in no one of them");
    assert!(lock(&w.asked).runs.is_empty());
}

/// An entry of the pinned list that was selected before the ticks is not
/// what is unpinned: the ticked messages are.
#[gpui::test]
fn ticks_take_over_from_the_pinned_list(cx: &mut TestAppContext) {
    let pinned = |key| {
        let mut row = text(key);
        row.pinned = true;
        row
    };
    let mut w = Shown::new(cx, vec![pinned(1), pinned(2), text(3)]);
    let panel = w.panel;
    w.workspace.update(w.cx, |ws, _| {
        let entry = Some(RowKey(900));
        ws.show_pinned_list(panel, 0, RoomKey(1), vec![pinned(900)], entry);
    });
    w.settle();
    for row in [1, 2] {
        let at = w.tick(row);
        w.click(at);
    }
    w.module(HostRequest::UnpinSelected);
    assert_eq!(lock(&w.asked).pins, [(false, vec![1, 2])]);
}

/// Where the room asks which account sends, trying again asks in the panel
/// that shows it, and the task stays listed until its rest is on its way.
#[gpui::test]
fn trying_again_asks_and_loses_nothing(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx, (1..=3).map(text).collect());
    w.keys("secondary-a");
    w.react("+");
    for at in 0..3 {
        w.answers(0, at, Err(Failure::NoSuchMessage));
    }
    {
        let mut asked = lock(&w.asked);
        asked.runs.clear();
        asked.asks = true;
    }
    w.settle();
    assert_eq!(w.tasks(), ["missed: 0 of 3"]);
    w.keys("secondary-shift-b");
    w.keys("j r");
    assert!(lock(&w.asked).runs.is_empty());
    assert_eq!(w.tasks(), ["missed: 0 of 3"], "it is still there");
    let held = w.workspace.read_with(w.cx, |ws, _| {
        ws.timeline_ui[&w.panel].send_confirm.is_some()
    });
    assert!(held, "the room's panel asks");
}

/// Where an account can't report any more, as where its server stopped to take
/// reports, those that failed are not tried again.
#[gpui::test]
fn no_report_is_tried_again_where_reporting_does_not_work(cx: &mut TestAppContext) {
    use super::switches::{ON, account};
    use kyubi_core::gate::GateReason;

    let mut w = Shown::new(cx, vec![text(1), text(2)]);
    w.workspace
        .update(w.cx, |ws, _| account(ws, "reporting", ON));
    w.keys("secondary-a");
    w.module(HostRequest::ReportSelectedEvent);
    w.cx.dispatch_action(super::super::reporting::actions::Send);
    w.settle();
    assert_eq!(lock(&w.asked).runs.len(), 1);
    for at in 0..2 {
        w.answers(0, at, Err(Failure::NoSuchMessage));
    }
    lock(&w.asked).runs.clear();
    w.settle();
    w.workspace.update(w.cx, |ws, _| {
        account(ws, "reporting", GateReason::Server);
    });
    w.keys("secondary-shift-b");
    w.keys("j r");
    assert!(lock(&w.asked).runs.is_empty());
    assert_eq!(w.tasks(), ["missed: 0 of 2"]);
}

/// A step about a message of somebody without a name is drawn with their
/// ID, and a screen reader is not told it.
#[gpui::test]
fn a_step_tells_a_screen_reader_no_id(cx: &mut TestAppContext) {
    let mut nameless = text(1);
    nameless.sender = Some(UserKey(9));
    nameless.sender_name = "@ana:example.org".to_owned();
    assert!(nameless.named_by_id());
    let mut w = Shown::new(cx, vec![nameless, text(2)]);
    w.keys("secondary-a");
    w.react("+");
    w.keys("secondary-shift-b");
    w.keys("j l");
    let tree = w.tree();
    assert!(tree.contains("Someone without a name"), "{tree}");
    assert!(!tree.contains("@ana"), "{tree}");
}

/// Several are reported for one reason, the account's own left out, and one
/// that is refused keeps the task from ending well.
#[gpui::test]
fn several_are_reported_for_one_reason(cx: &mut TestAppContext) {
    let mut own = text(2);
    own.own = true;
    let mut w = Shown::new(cx, vec![text(1), own, text(3)]);
    w.keys("secondary-a");
    w.module(HostRequest::ReportSelectedEvent);
    assert!(lock(&w.asked).runs.is_empty(), "the reason is asked for");
    w.cx.simulate_input("spam");
    w.settle();
    w.cx.dispatch_action(super::super::reporting::actions::Send);
    w.settle();
    {
        let asked = lock(&w.asked);
        assert_eq!(asked.runs[0].rows, [1, 3]);
        assert!(matches!(&asked.runs[0].act, MessagesAct::Report { reason } if reason == "spam"));
    }
    w.answers(0, 0, Ok(()));
    w.answers(0, 1, Err(Failure::NoSuchMessage));
    lock(&w.asked).runs.clear();
    w.settle();
    assert_eq!(w.tasks(), ["missed: 1 of 2"]);
}

/// The files of several messages go to one folder, one after the other,
/// under names that replace no file; a cancel keeps what is there.
#[gpui::test]
fn several_files_go_to_one_folder(cx: &mut TestAppContext) {
    let folder = Folder::new();
    std::fs::write(folder.0.join("notes.txt"), b"old").expect("a file");
    let file = |key| file_row(key, "notes.txt", FileKind::File);
    let mut w = Shown::new(cx, vec![file(1), text(2), file(3), file(4)]);
    w.keys("secondary-a");
    // The file card's own button is about that file alone, the bar's about
    // all.
    w.bar(".save");
    assert!(w.cx.did_prompt_for_paths(), "one folder is asked for");
    let chosen = folder.0.clone();
    w.cx.simulate_path_prompt_response(|asked| {
        assert!(asked.directories && !asked.files && !asked.multiple);
        Some(vec![chosen])
    });
    w.settle();
    assert_eq!(w.tasks(), ["running: 0 of 3"]);
    let answer = |w: &mut Shown<'_>, bytes: &[u8]| {
        let (file, done) = {
            let mut asked = lock(&w.asked);
            assert_eq!(asked.files.len(), 1, "one at a time");
            asked.files.remove(0)
        };
        let _sent = done.send(Ok(ReceivedFile::new(bytes.to_vec(), "notes.txt")));
        w.settle();
        file.0
    };
    assert_eq!(answer(&mut w, b"one"), 1);
    assert_eq!(answer(&mut w, b"three"), 3);
    let read = |name: &str| std::fs::read(folder.0.join(name)).ok();
    assert_eq!(read("notes.txt").as_deref(), Some(b"old".as_slice()));
    assert_eq!(read("notes (2).txt").as_deref(), Some(b"one".as_slice()));
    assert_eq!(read("notes (3).txt").as_deref(), Some(b"three".as_slice()));
    w.keys("secondary-shift-b");
    w.keys("j x");
    assert_eq!(w.tasks(), ["cancelled: 2 of 3"]);
    assert!(
        lock(&w.asked).files[0].1.is_closed(),
        "the download is given up"
    );
    assert_eq!(read("notes (4).txt"), None);
}
