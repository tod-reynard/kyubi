// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the inbox (`inbox.rs`, D430, D431): it opens as a tab of
//! the bottom dock; it lists the unread rooms of every account with the
//! messages that notified; what was read, here or
//! elsewhere, and what was deleted leaves it; opening a row opens its room
//! at the message, wherever it stands (`landing.rs`, D435); marking read
//! asks the room's own account alone, and marking all asks first, lets the
//! accounts take turns and is a task (D1082).

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use eyeball_im::{Vector, VectorDiff};
use gpui::{Entity, Focusable as _, Modifiers, TestAppContext, VisualTestContext};
use kyubi_core::layout::{OpenKind, Region};
use kyubi_core::levels::{Level, LevelFrom, RoomLevel};
use kyubi_core::notify::{ContentLevel, NotifySettings, SharedEvent};
use kyubi_core::quiet::Mute;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command};
use kyubi_matrix::account::links::{LinkCommand, LinkedEvent};
use kyubi_matrix::account::look::{LookEvent, LookFurther};
use kyubi_matrix::account::mark_read::{MarkRead, Marked, NotRead};
use kyubi_matrix::account::notify::{NotifyFacts, ReadPart};
use kyubi_matrix::account::quiet::Mutes;
use kyubi_matrix::account::rows::{
    Membership, RoomActivity, RoomEntry, RoomKey, RowContent, RowKey, TimelineRow,
};
use kyubi_matrix::account::threads::{ThreadCommand, ThreadEvent, ThreadKey};
use kyubi_matrix::account::unread::{ReceiptAnswer, ReceiptAt, UnreadCommand};
use kyubi_matrix::key_pool::FAN_OUT_MAX_GAP_MS;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::KeymapPreset;
use tokio::sync::oneshot;

use super::super::inbox::InboxSnap;

use super::super::quiet::NO_HOURS;
use super::super::stage_tests::{Config, connect, show, staged};
use super::super::tasks::{TaskSnap, actions as task_actions};
use super::super::{PanelKind, Workspace};
use super::rich::html_row;
use super::{message_row, model, vim_workspace_of, workspace_in, workspace_of};
use crate::notify::actions::{
    ConfirmMarkAll, FilterArg, MarkAllRead, MarkRead as MarkReadAction, Open as OpenNotification,
    OpenInbox, OpenNextUnread, OpenSelected, PreviewSelected, Select, SelectLast, SetFilter,
    SplitArg, SplitSelected, ToggleRead,
};
use crate::snapshot::ModelSnap;
use crate::views::ViewKind;

mod deleted;
mod look_rooms;
mod numbers;
pub(super) mod put_out;
mod read_together;
mod requests;
mod tabs;

/// A time every message here is near, in milliseconds.
const NOON: u64 = 1_766_000_000_000;

/// The marks an actor was asked for, oldest first.
type Marks = Arc<Mutex<Vec<MarkRead>>>;

/// An actor that keeps the marks it is asked for. It says of every event
/// that it is row 7 of its room's timeline, but of event 66 that the
/// timeline does not hold it, unless its thread's does, where it is row 8,
/// and that the thread of every root is 5.
struct Marking {
    acct: AcctId,
    marks: Marks,
}

/// Where a [`Marking`] actor finds `event`, once a timeline was loaded back.
const fn reached(event: SharedEvent, thread: Option<ThreadKey>) -> LinkedEvent {
    match (event.id, thread) {
        (66, None) => LinkedEvent::NotLoaded(1),
        (66, Some(_)) => LinkedEvent::Row(RowKey(8)),
        _ => LinkedEvent::Row(RowKey(7)),
    }
}

impl AccountHandle for Marking {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match command {
            Command::MarkRead(mark) => self
                .marks
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(mark),
            Command::Links(LinkCommand::Locate { event, done, .. }) => {
                let _told = done.send(Some(reached(event, None)));
            }
            Command::Reach(reach) => {
                let found = reached(reach.event, reach.thread);
                let _told = reach.done.send(Some(found));
            }
            Command::Threads(ThreadCommand::Find { done, .. }) => {
                let _told = done.send(Some(ThreadKey(5)));
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// An actor that keeps the questions where an event stands, for the test to
/// answer, and the rooms it was asked to look further back in.
struct Late {
    acct: AcctId,
    asked: Mutex<Vec<oneshot::Sender<Option<LinkedEvent>>>>,
    looks: Mutex<Vec<LookFurther>>,
}

impl Late {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            acct: AcctId::new_random(),
            asked: Mutex::default(),
            looks: Mutex::default(),
        })
    }

    /// The one question that is open.
    fn question(&self) -> oneshot::Sender<Option<LinkedEvent>> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        let asked = std::mem::take(&mut *asked);
        let [question] = <[_; 1]>::try_from(asked).expect("one question");
        question
    }
}

impl AccountHandle for Late {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let done = match command {
            Command::Links(LinkCommand::Locate { done, .. }) => done,
            Command::Reach(reach) => reach.done,
            // No receipt stands anywhere, so nothing is looked for.
            Command::Unread(UnreadCommand::Receipt { done, .. }) => {
                let answer = ReceiptAnswer {
                    at: ReceiptAt::Never,
                    newest: None,
                };
                let _told = done.send(answer);
                return Ok(());
            }
            Command::LookFurther(look) => {
                let mut looks = self.looks.lock().unwrap_or_else(PoisonError::into_inner);
                looks.push(look);
                return Ok(());
            }
            _ => return Ok(()),
        };
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.push(done);
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// Handles of `count` accounts, and what each was asked to mark.
fn accounts(count: usize) -> (Vec<Arc<dyn AccountHandle>>, Vec<Marks>) {
    let marks: Vec<Marks> = (0..count).map(|_| Marks::default()).collect();
    let handles = marks.iter().map(|marks| {
        Arc::new(Marking {
            acct: AcctId::new_random(),
            marks: Arc::clone(marks),
        }) as Arc<dyn AccountHandle>
    });
    (handles.collect(), marks)
}

/// The marks asked for so far, and none after.
fn asked(marks: &Marks) -> Vec<MarkRead> {
    std::mem::take(&mut *marks.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Answers each room of a mark with how far it was read, and ends it.
fn answer(ask: MarkRead, read: impl Fn(RoomKey) -> Option<Vec<(ReadPart, u64)>>) {
    for asked in &ask.rooms {
        let room = asked.room;
        // An account that was removed listens no more.
        let _told = ask.done.send(Marked {
            room,
            read: read(room).ok_or(NotRead::Failed),
        });
    }
    // It has nothing more to say.
    drop(ask);
}

/// Whether the account has been told that its turn has come.
fn told(ask: &mut MarkRead) -> bool {
    ask.turn
        .as_mut()
        .is_some_and(|turn| turn.try_recv().is_ok())
}

/// Lets `ms` milliseconds pass.
fn wait(cx: &mut VisualTestContext, ms: u32) {
    cx.executor()
        .advance_clock(Duration::from_millis(u64::from(ms)));
    cx.run_until_parked();
}

/// A room with `unread` messages that notify, `mentions` of them mentions.
fn room(key: u64, name: &str, unread: u64, mentions: u64) -> RoomEntry {
    let handle: Arc<dyn AccountHandle> = Arc::new(super::rich::Quiet {
        acct: AcctId::new_random(),
    });
    let mut entry = model(handle, 0).rooms.pop_front().expect("room 1");
    entry.room = RoomKey(key);
    name.clone_into(&mut entry.name);
    entry.messages = unread;
    entry.notifications = unread;
    entry.highlights = mentions;
    entry
}

/// Lets account `account` list `rooms`, the first the latest active.
fn list(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    account: usize,
    rooms: Vec<RoomEntry>,
) {
    let activity = rooms
        .iter()
        .zip(0..)
        .map(|(entry, i)| {
            let at = NOON - i;
            let silenced = false;
            (entry.room, RoomActivity { at, silenced })
        })
        .collect();
    let values: Vector<RoomEntry> = rooms.into_iter().collect();
    workspace.update(cx, |ws, cx| {
        ws.account_event(account, AccountEvent::Activity(activity), cx);
        let rooms = AccountEvent::Rooms(vec![VectorDiff::Reset { values }]);
        ws.account_event(account, rooms, cx);
    });
    cx.run_until_parked();
}

/// Message `id` of `room`, by its key at one account and in the profile.
fn message(room: u64, id: u64, body: &str) -> NotifyFacts {
    NotifyFacts {
        room: RoomKey(room),
        event: SharedEvent { room, id },
        at: NOON + id,
        root: None,
        in_thread: None,
        read: false,
        sender: 500,
        encrypted: false,
        push_notify: true,
        loud: false,
        push_highlight: false,
        everyone: false,
        thread: None,
        sender_name: "Carol".to_owned(),
        sender_named: true,
        room_name: String::new(),
        body: body.to_owned(),
        html: None,
        settings: NotifySettings {
            // What holds a banner back does not keep a message out.
            enabled: false,
            content: ContentLevel::Generic,
            images: false,
            show_account: true,
            from_own_accounts: false,
            encrypted_text: false,
            show_room: false,
            do_not_disturb: false,
        },
        own: vec![900],
        hours: NO_HOURS,
    }
}

fn tell(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    account: usize,
    event: AccountEvent,
) {
    workspace.update(cx, |ws, cx| ws.account_event(account, event, cx));
    cx.run_until_parked();
}

fn arrive(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    account: usize,
    facts: NotifyFacts,
) {
    let event = AccountEvent::Notification(Box::new(facts));
    tell(workspace, cx, account, event);
}

/// The inbox's view model.
fn inbox(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> InboxSnap {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws
            .layout
            .find(ViewKind::Notifications.key())
            .expect("the inbox is open");
        match ws.panel_model(panel, cx) {
            Some(ModelSnap::Inbox(snap)) => snap,
            other => panic!("no inbox: {other:?}"),
        }
    })
}

/// The rows, each as its account, kind and name or text.
fn rows(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    let rows = inbox(workspace, cx).rows;
    rows.iter()
        .map(|row| match row.kind {
            "message" => format!("  {}", row.text.as_deref().unwrap_or_default()),
            "unchecked" => row.text.clone().unwrap_or_default(),
            kind => format!("{} {kind} {}", row.account, row.name),
        })
        .collect()
}

fn act(cx: &mut VisualTestContext, action: impl gpui::Action) {
    cx.dispatch_action(action);
    cx.run_until_parked();
}

fn status(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.status.as_ref().map(|line| line.text().to_string())
    })
}

/// The room the focused panel shows, by its account and key.
fn shown(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<(usize, u64)> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_kind(ws.layout.focused_panel()) {
            PanelKind::Timeline(account, room) => Some((account, room.0)),
            _ => None,
        }
    })
}

/// The inbox opens as a tab of the bottom dock with nothing in it, and
/// lists every account's unread rooms once there are some: the room with a
/// mention, then the others, each with its messages, newest first. A read
/// room is not listed.
#[gpui::test]
fn it_lists_every_accounts_unread_rooms(cx: &mut TestAppContext) {
    let (handles, _) = accounts(2);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    let region = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let group = ws.layout.group_of(ws.layout.focused_panel());
        assert_eq!(
            ws.panel_kind(ws.layout.focused_panel()),
            PanelKind::View(ViewKind::Notifications),
            "it has the focus"
        );
        group.and_then(|group| ws.layout.region_of(group))
    });
    assert_eq!(region, Some(Region::Bottom));
    let empty = inbox(&workspace, cx);
    assert!(empty.rows.is_empty() && empty.selected.is_none());

    list(
        &workspace,
        cx,
        0,
        vec![room(1, "general", 2, 0), room(2, "quiet", 0, 0)],
    );
    list(&workspace, cx, 1, vec![room(3, "garden", 1, 1)]);
    arrive(&workspace, cx, 0, message(1, 10, "first"));
    arrive(&workspace, cx, 0, message(1, 11, "second\nline"));
    let mut mention = message(3, 12, "you there?");
    mention.push_highlight = true;
    arrive(&workspace, cx, 1, mention);

    assert_eq!(
        rows(&workspace, cx),
        [
            "2 room garden",
            "  you there?",
            "1 room general",
            "  second line",
            "  first",
        ]
    );
    assert_eq!(inbox(&workspace, cx).waiting, 3);

    act(
        cx,
        SetFilter {
            filter: FilterArg::Mentions,
        },
    );
    assert_eq!(rows(&workspace, cx), ["2 room garden", "  you there?"]);
    cx.simulate_keystrokes("{");
    cx.run_until_parked();
    assert_eq!(inbox(&workspace, cx).filter, "all", "the key turns back");
}

/// What the account read on another device, and what was deleted, leaves
/// the inbox; a message that was read before it was heard of never enters.
/// "Show read" lists what was read again, marked as read.
#[gpui::test]
fn what_was_read_or_deleted_leaves_it(cx: &mut TestAppContext) {
    let (handles, _) = accounts(1);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    list(&workspace, cx, 0, vec![room(1, "general", 3, 0)]);
    for (id, body) in [(10, "one"), (11, "two"), (12, "three")] {
        arrive(&workspace, cx, 0, message(1, id, body));
    }
    let deleted = AccountEvent::Deleted(SharedEvent { room: 1, id: 12 });
    tell(&workspace, cx, 0, deleted);
    assert_eq!(rows(&workspace, cx), ["1 room general", "  two", "  one"]);

    let read = |at| AccountEvent::ReadUpTo {
        room: RoomKey(1),
        part: ReadPart::Whole,
        at,
    };
    tell(&workspace, cx, 0, read(NOON + 10));
    assert_eq!(rows(&workspace, cx), ["1 room general", "  two"]);

    tell(&workspace, cx, 0, read(NOON + 13));
    // Read elsewhere before it was heard of here, as the account says.
    let mut late = message(1, 13, "four");
    late.read = true;
    arrive(&workspace, cx, 0, late);
    list(&workspace, cx, 0, vec![room(1, "general", 0, 0)]);
    assert_eq!(rows(&workspace, cx), Vec::<String>::new());

    act(cx, ToggleRead);
    let all = inbox(&workspace, cx);
    let read: Vec<_> = all.rows.iter().map(|row| (row.kind, row.read)).collect();
    assert_eq!(
        read,
        [
            ("room", true),
            ("message", true),
            ("message", true),
            ("message", true)
        ]
    );
}

/// A sender with no display name is drawn by their user ID, which no
/// snapshot carries, and a text with a spoiler is not shown.
#[gpui::test]
fn it_names_nobody_by_id_and_shows_no_spoiler(cx: &mut TestAppContext) {
    let (handles, _) = accounts(1);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    list(&workspace, cx, 0, vec![room(1, "general", 1, 0)]);
    let mut facts = message(1, 10, "the end");
    facts.sender_name = "@carol:example.org".to_owned();
    facts.sender_named = false;
    facts.html = Some("<span data-mx-spoiler>the end</span>".to_owned());
    arrive(&workspace, cx, 0, facts);
    let said = format!("{:?}", inbox(&workspace, cx));
    assert!(
        !said.contains("carol") && !said.contains("the end"),
        "{said}"
    );
    assert!(said.contains("someone without a display name"), "{said}");
}

/// However long the sender's name or user ID is, it stays on its row's one
/// line, and a user ID keeps its server.
#[gpui::test]
fn a_long_sender_stays_on_one_line(cx: &mut TestAppContext) {
    let (handles, _) = accounts(1);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    list(&workspace, cx, 0, vec![room(1, "general", 1, 0)]);
    let mut facts = message(1, 10, "first");
    facts.sender_name = "Ada".to_owned();
    arrive(&workspace, cx, 0, facts.clone());
    let short = cx.debug_bounds("name").expect("the name is drawn").size;
    let names = [
        (
            "Harbour \u{1f1ef}\u{1f1f5} (Keeper of the Many Small Boats)",
            true,
        ),
        (
            "@keeper-of-the-many-small-boats-in-the-harbour:example.org",
            false,
        ),
    ];
    for (id, (name, named)) in (11..).zip(names) {
        tell(
            &workspace,
            cx,
            0,
            AccountEvent::Deleted(SharedEvent {
                room: 1,
                id: id - 1,
            }),
        );
        facts.event.id = id;
        facts.sender_name = name.to_owned();
        facts.sender_named = named;
        arrive(&workspace, cx, 0, facts.clone());
        let drawn = if named { "name" } else { "name-id-0" };
        let long = cx.debug_bounds(drawn).expect("it is drawn").size;
        assert!(long.height < short.height * 1.5, "{name}: {long:?}");
        assert!(long.width > short.width, "{name}: {long:?}");
    }
    let server = cx.debug_bounds("name-id-0-server").expect("it is drawn");
    let whole = cx.debug_bounds("name-id-0").expect("it is drawn");
    assert!(server.right() <= whole.right() + gpui::px(0.5), "in full");
}

/// Each profile has an inbox of its own (D240): what arrives in the one
/// behind is not in the inbox the window shows, and is there when the
/// profile comes forward.
#[gpui::test]
fn each_profile_has_an_inbox_of_its_own(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let (home, _) = connect(&stage, cx, "default", accounts(1).0);
    act(cx, OpenInbox);
    list(&home, cx, 0, vec![room(1, "general", 0, 0)]);
    let (work, _) = connect(&stage, cx, "work", accounts(1).0);
    act(cx, OpenInbox);
    list(&work, cx, 0, vec![room(1, "planning", 0, 0)]);

    list(&home, cx, 0, vec![room(1, "general", 1, 0)]);
    arrive(&home, cx, 0, message(1, 10, "at home"));
    assert_eq!(rows(&work, cx), Vec::<String>::new());
    list(&work, cx, 0, vec![room(1, "planning", 1, 0)]);
    arrive(&work, cx, 0, message(1, 10, "at work"));
    assert_eq!(rows(&work, cx), ["1 room planning", "  at work"]);

    assert_eq!(show(&stage, cx, "default"), home);
    assert_eq!(rows(&home, cx), ["1 room general", "  at home"]);
}

/// The answer to where an opened message stands can come after another
/// profile took the window: its view opens behind, and the keys stay where
/// they are.
#[gpui::test]
fn a_late_answer_leaves_the_keys_to_the_profile_shown(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let late = Late::new();
    let handle: Arc<dyn AccountHandle> = Arc::<Late>::clone(&late);
    let (home, _) = connect(&stage, cx, "default", vec![handle]);
    act(cx, OpenInbox);
    list(&home, cx, 0, vec![room(1, "general", 1, 0)]);
    arrive(&home, cx, 0, message(1, 10, "far back"));
    cx.simulate_keystrokes("j enter");
    cx.run_until_parked();
    assert_eq!(shown(&home, cx), Some((0, 1)));

    let (_work, _) = connect(&stage, cx, "work", accounts(1).0);
    let had = cx.update(|window, cx| window.focused(cx));
    assert!(had.is_some());
    for _ in ["as it is loaded", "loaded back"] {
        let _told = late.question().send(Some(LinkedEvent::NotLoaded(1)));
        cx.run_until_parked();
    }
    assert_eq!(cx.update(|window, cx| window.focused(cx)), had);
    assert_eq!(shown(&home, cx), None, "the view at the message is open");
}

/// The rooms whose timelines wait for the message they were opened for.
fn seeking(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<u64> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panels = ws.layout.panels().into_iter();
        let seeking = panels.filter(|panel| ws.readers.seeks(panel.raw()));
        seeking
            .filter_map(|panel| match ws.panel_kind(panel) {
                PanelKind::Timeline(_, room) => Some(room.0),
                _ => None,
            })
            .collect()
    })
}

/// A room does not wait for ever for the message it was opened for: not for
/// one that was deleted, whose row cannot be selected, and not once another
/// message was opened.
#[gpui::test]
fn a_room_stops_waiting_for_a_message_that_cannot_be_gone_to(cx: &mut TestAppContext) {
    let (handles, _) = accounts(1);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    let rooms = vec![room(1, "general", 1, 0), room(2, "garden", 1, 0)];
    list(&workspace, cx, 0, rooms);
    arrive(&workspace, cx, 0, message(1, 10, "one"));
    arrive(&workspace, cx, 0, message(2, 11, "two"));
    cx.simulate_keystrokes("j enter");
    cx.run_until_parked();
    assert_eq!(shown(&workspace, cx), Some((0, 1)));
    assert_eq!(seeking(&workspace, cx), [1]);
    act(cx, OpenInbox);
    cx.simulate_keystrokes("k k");
    let direction = SplitArg::Right;
    act(cx, SplitSelected { direction });
    assert_eq!(shown(&workspace, cx), Some((0, 2)));
    assert_eq!(seeking(&workspace, cx), [2]);

    let mut deleted = message_row(7, false);
    deleted.content = RowContent::Other;
    let values = [deleted, message_row(8, false)].into_iter().collect();
    let timeline = AccountEvent::Timeline {
        room: RoomKey(2),
        diffs: vec![VectorDiff::Reset { values }],
        carried: Vec::new(),
    };
    tell(&workspace, cx, 0, timeline);
    assert_eq!(seeking(&workspace, cx), Vec::<u64>::new());
}

/// Two accounts are in one room. A message is listed under the one that
/// heard of it first, unless it mentions the other: then under that one, as
/// a mention, though the first has read it. What the first has read and the
/// other has not is under the other too (IB-46).
#[gpui::test]
fn a_mention_is_listed_under_the_account_it_mentions(cx: &mut TestAppContext) {
    let (handles, _) = accounts(2);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    list(&workspace, cx, 0, vec![room(1, "general", 2, 1)]);
    list(&workspace, cx, 1, vec![room(1, "general", 2, 0)]);
    arrive(&workspace, cx, 1, message(1, 10, "for all"));
    arrive(&workspace, cx, 0, message(1, 10, "for all"));
    arrive(&workspace, cx, 1, message(1, 11, "for one"));
    let read = AccountEvent::ReadUpTo {
        room: RoomKey(1),
        part: ReadPart::Whole,
        at: NOON + 11,
    };
    tell(&workspace, cx, 1, read);
    let mut mention = message(1, 11, "for one");
    mention.push_highlight = true;
    arrive(&workspace, cx, 0, mention);
    assert_eq!(
        rows(&workspace, cx),
        ["1 room general", "  for one", "  for all"]
    );
    let all = inbox(&workspace, cx).rows;
    assert!(all.get(1).is_some_and(|row| row.mention));
}

/// A reply the timeline does not hold, as it stands in its thread alone,
/// opens that thread; a preview of it opens nothing beside the room.
#[gpui::test]
fn a_reply_in_a_thread_opens_its_thread(cx: &mut TestAppContext) {
    let (handles, _) = accounts(1);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    list(&workspace, cx, 0, vec![room(1, "general", 0, 0)]);
    let mut reply = message(1, 66, "a reply");
    reply.root = Some(SharedEvent { room: 1, id: 9 });
    arrive(&workspace, cx, 0, reply);
    let threads = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let kinds = ws.layout.panels().into_iter().map(|p| ws.panel_kind(p));
            kinds
                .filter(|kind| matches!(kind, PanelKind::Thread(0, RoomKey(1), ThreadKey(5))))
                .count()
        })
    };
    cx.simulate_keystrokes("j p");
    cx.run_until_parked();
    assert_eq!(threads(cx), 0);
    act(cx, OpenSelected);
    assert_eq!(threads(cx), 1);
    let left = seeking(&workspace, cx);
    assert_eq!(left, Vec::<u64>::new(), "the room's timeline does not wait");
    let values: Vector<TimelineRow> = [html_row(8, "a reply", ""), html_row(9, "later", "")]
        .into_iter()
        .collect();
    let rows = ThreadEvent::Timeline {
        room: RoomKey(1),
        thread: ThreadKey(5),
        diffs: vec![VectorDiff::Reset { values }],
    };
    tell(&workspace, cx, 0, AccountEvent::Threads(rows));
    let selected = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel().raw();
        ws.threads.selected_row(panel)
    });
    assert_eq!(selected, Some(RowKey(8)));
}

/// A message that came without its text, as one does before its key, says
/// so, until another account hears of it with the text.
#[gpui::test]
fn a_message_without_its_text_says_so(cx: &mut TestAppContext) {
    let (handles, _) = accounts(2);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    list(&workspace, cx, 0, vec![room(1, "general", 1, 0)]);
    let mut facts = message(1, 10, "");
    facts.encrypted = true;
    arrive(&workspace, cx, 0, facts);
    assert_eq!(
        rows(&workspace, cx),
        ["1 room general", "  An encrypted message"]
    );
    arrive(&workspace, cx, 1, message(1, 10, "in the clear"));
    assert_eq!(rows(&workspace, cx), ["1 room general", "  in the clear"]);
}

/// `enter` on a message opens its room and selects the message once the
/// timeline's rows are here; `p` shows the room and keeps the focus in the
/// inbox; a click on a room's line opens it.
#[gpui::test]
fn a_row_opens_its_room_at_the_message(cx: &mut TestAppContext) {
    let (handles, _) = accounts(1);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    list(
        &workspace,
        cx,
        0,
        vec![room(1, "general", 1, 0), room(2, "garden", 1, 0)],
    );
    arrive(&workspace, cx, 0, message(1, 10, "here"));
    cx.simulate_keystrokes("j enter");
    cx.run_until_parked();
    assert_eq!(shown(&workspace, cx), Some((0, 1)));
    let selected = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let panel = ws.layout.focused_panel().raw();
            ws.timeline_ui.get(&panel).and_then(|ui| ui.selected)
        })
    };
    assert_eq!(selected(cx), None, "no rows yet");
    let values: Vector<TimelineRow> = [html_row(6, "before", ""), html_row(7, "here", "")]
        .into_iter()
        .collect();
    let timeline = AccountEvent::Timeline {
        room: RoomKey(1),
        diffs: vec![VectorDiff::Reset { values }],
        carried: Vec::new(),
    };
    tell(&workspace, cx, 0, timeline);
    assert_eq!(selected(cx), Some(RowKey(7)));

    act(cx, OpenInbox);
    arrive(&workspace, cx, 0, message(2, 11, "there"));
    let garden = cx.update(|_, cx| workspace.read(cx).interned_context(0, RoomKey(2)));
    act(
        cx,
        Select {
            room: garden,
            ..Select::default()
        },
    );
    act(cx, PreviewSelected);
    assert_eq!(shown(&workspace, cx), None, "the inbox keeps the focus");
    act(cx, OpenSelected);
    assert_eq!(shown(&workspace, cx), Some((0, 2)));
}

/// `shift-r` asks the room's own account, naming its threads, and takes the
/// messages out once the receipts are out. A failure says so and leaves
/// them.
#[gpui::test]
fn marking_a_room_read_asks_its_own_account(cx: &mut TestAppContext) {
    let (handles, marks) = accounts(2);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    list(&workspace, cx, 1, vec![room(3, "garden", 2, 0)]);
    let mut reply = message(3, 10, "a reply");
    let root = SharedEvent { room: 3, id: 9 };
    reply.root = Some(root);
    arrive(&workspace, cx, 1, reply);
    arrive(&workspace, cx, 1, message(3, 11, "beside it"));

    cx.simulate_keystrokes("shift-r");
    cx.run_until_parked();
    assert!(marks.first().is_some_and(|marks| asked(marks).is_empty()));
    let second = marks.get(1).expect("two accounts");
    let mut asks = asked(second);
    let ask = asks.pop().expect("one mark");
    assert!(asks.is_empty());
    let [garden] = ask.rooms.as_slice() else {
        panic!("one room: {:?}", ask.rooms);
    };
    assert_eq!(
        (garden.room, garden.threads.as_slice()),
        (RoomKey(3), &[root][..])
    );

    answer(ask, |_| None);
    cx.run_until_parked();
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("One room could not be marked read")
    );
    assert_eq!(rows(&workspace, cx).len(), 3);

    act(cx, MarkReadAction::default());
    let ask = asked(second).pop().expect("asked again");
    // Two more arrive before the receipts are out: they stay.
    let mut later = message(3, 21, "a later reply");
    later.root = Some(root);
    arrive(&workspace, cx, 1, later);
    arrive(&workspace, cx, 1, message(3, 20, "later"));
    answer(ask, |_| {
        Some(vec![
            (ReadPart::Whole, NOON + 11),
            (ReadPart::Thread(root), NOON + 10),
        ])
    });
    cx.run_until_parked();
    assert_eq!(
        rows(&workspace, cx),
        ["2 room garden", "  a later reply", "  later"]
    );
    list(&workspace, cx, 1, vec![room(3, "garden", 0, 0)]);
    let read = AccountEvent::ReadUpTo {
        room: RoomKey(3),
        part: ReadPart::Whole,
        at: NOON + 21,
    };
    tell(&workspace, cx, 1, read);
    assert_eq!(rows(&workspace, cx), Vec::<String>::new());
}

/// "Mark all read" asks first, and `escape` marks nothing. Confirmed, each
/// account is asked at once for its own unread rooms and no invitation, but
/// sends nothing before its turn: after a gap, and once the account before
/// is done, however long that takes. Meanwhile nothing starts another run.
#[gpui::test]
fn marking_all_read_asks_first_and_takes_turns(cx: &mut TestAppContext) {
    let (handles, marks) = accounts(2);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    let mut invited = room(4, "book club", 0, 0);
    invited.membership = Membership::Invited;
    list(
        &workspace,
        cx,
        0,
        vec![room(1, "general", 2, 0), room(2, "garden", 1, 0)],
    );
    list(&workspace, cx, 1, vec![room(3, "kitchen", 1, 0), invited]);
    arrive(&workspace, cx, 0, message(1, 10, "one"));
    arrive(&workspace, cx, 0, message(2, 11, "two"));
    arrive(&workspace, cx, 1, message(3, 12, "three"));

    act(cx, MarkAllRead);
    assert_eq!(inbox(&workspace, cx).asking, Some(3));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(inbox(&workspace, cx).asking, None);
    assert!(marks.iter().all(|marks| asked(marks).is_empty()));

    act(cx, MarkAllRead);
    act(cx, ConfirmMarkAll);
    let mut runs: Vec<MarkRead> = marks.iter().flat_map(asked).collect();
    let rooms: Vec<Vec<u64>> = runs
        .iter()
        .map(|run| run.rooms.iter().map(|read| read.room.0).collect())
        .collect();
    assert_eq!(rooms, [vec![2, 1], vec![3]], "as listed");
    assert!(!runs.iter_mut().any(told), "after a gap");

    act(cx, MarkAllRead);
    assert_eq!(inbox(&workspace, cx).asking, None, "one run at a time");
    wait(cx, FAN_OUT_MAX_GAP_MS);
    let first = runs.iter_mut().position(told).expect("one has its turn");
    let first = runs.remove(first);
    let mut second = runs.pop().expect("two accounts");
    wait(cx, 10 * FAN_OUT_MAX_GAP_MS);
    assert!(!told(&mut second), "the first is not done");
    answer(first, |_| Some(vec![(ReadPart::Whole, NOON)]));
    cx.run_until_parked();
    assert!(!told(&mut second), "after a gap of its own");
    wait(cx, FAN_OUT_MAX_GAP_MS);
    assert!(told(&mut second));
    answer(second, |_| Some(vec![(ReadPart::Whole, NOON)]));
    cx.run_until_parked();
    let said = cx.update(|_, cx| workspace.read(cx).notice.clone());
    assert_eq!(said.as_deref(), Some("Marked 3 rooms read"));
    act(cx, MarkAllRead);
    assert!(inbox(&workspace, cx).asking.is_some(), "and then again");
}

/// The tasks that are listed: how each stands, and how many of its rooms
/// are done, not done and never sent.
fn tasks(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    let snap = cx.update(|_, cx| workspace.read(cx).tasks_snap());
    let line = |task: &TaskSnap| {
        let TaskSnap {
            state,
            done,
            not_done,
            not_sent,
            ..
        } = task;
        format!("{state}: {done}, {not_done}, {not_sent} of {}", task.steps)
    };
    snap.tasks.iter().map(line).collect()
}

/// Answers for the room at `at` of a mark that goes on.
fn answer_one(ask: &MarkRead, at: usize, read: Result<Vec<(ReadPart, u64)>, NotRead>) {
    let room = ask.rooms.get(at).expect("a room").room;
    let _told = ask.done.send(Marked { room, read });
}

/// The keys of `count` unread rooms of account `at` from `first` on, each
/// with a message.
fn many(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    (at, first, count): (usize, u64, u64),
) {
    let keys = first..first + count;
    let rooms = keys
        .clone()
        .map(|key| room(key, &format!("room {key}"), 1, 0));
    list(workspace, cx, at, rooms.collect());
    for key in keys {
        arrive(workspace, cx, at, message(key, 1_000 + key, "hello"));
    }
}

/// Reads a room up to all of [`many`]'s messages.
fn all_read() -> Vec<(ReadPart, u64)> {
    vec![(ReadPart::Whole, NOON + 5_000)]
}

/// Marking a few rooms read is on the list of the tasks only once it takes
/// long, and gone from there when it is done; the status bar says how it
/// went (D1082).
#[gpui::test]
fn marking_a_few_rooms_read_is_listed_once_it_takes_long(cx: &mut TestAppContext) {
    let (handles, marks) = accounts(1);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    many(&workspace, cx, (0, 1, 19));
    act(cx, MarkAllRead);
    act(cx, ConfirmMarkAll);
    let ask = marks.iter().flat_map(asked).next().expect("one mark");
    assert_eq!(ask.rooms.len(), 19);
    wait(cx, 4_900);
    assert_eq!(tasks(&workspace, cx), Vec::<String>::new());
    wait(cx, 200);
    assert_eq!(tasks(&workspace, cx), ["running: 0, 0, 0 of 19"]);
    wait(cx, 5_000);
    answer(ask, |room| (room != RoomKey(7)).then(all_read));
    wait(cx, 5_000);
    assert_eq!(tasks(&workspace, cx), Vec::<String>::new());
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("1 room could not be marked read")
    );
}

/// Marking many rooms read is a task at once, and stays on the list when it
/// has ended. A cancel ends it: what waited stays unread, and "Try again"
/// asks for it without a question, but for what was read since. Only one
/// runs at a time.
#[gpui::test]
fn marking_many_rooms_read_is_a_task(cx: &mut TestAppContext) {
    let (handles, marks) = accounts(1);
    let (workspace, cx) = workspace_of(cx, handles);
    let marks = marks.first().expect("one account");
    act(cx, OpenInbox);
    many(&workspace, cx, (0, 1, 20));
    act(cx, MarkAllRead);
    act(cx, ConfirmMarkAll);
    let ask = asked(marks).pop().expect("one mark");
    let stop = ask.stop.clone().expect("it can be stopped");
    let at = |place: usize| ask.rooms.get(place).expect("a room").room;
    let (second, others) = (at(1), [at(2), at(19)]);
    assert_eq!(tasks(&workspace, cx), ["running: 0, 0, 0 of 20"]);
    answer_one(&ask, 0, Ok(all_read()));
    answer_one(&ask, 1, Err(NotRead::Failed));
    cx.run_until_parked();
    act(cx, task_actions::Open);
    act(cx, task_actions::Cancel::default());
    assert!(stop.asked(), "nothing more is sent");
    for place in 2..20 {
        answer_one(&ask, place, Err(NotRead::Stopped));
    }
    drop(ask);
    wait(cx, 60_000);
    assert_eq!(tasks(&workspace, cx), ["cancelled: 1, 1, 18 of 20"]);
    let said = cx.update(|_, cx| workspace.read(cx).notice.clone());
    assert_eq!(said.as_deref(), Some("Marked 1 of 20 rooms read"));

    // All but three are read elsewhere before the rest is asked for again.
    for key in 1..=20 {
        if key != second.0 && others.iter().all(|other| other.0 != key) {
            let elsewhere = AccountEvent::ReadUpTo {
                room: RoomKey(key),
                part: ReadPart::Whole,
                at: NOON + 5_000,
            };
            tell(&workspace, cx, 0, elsewhere);
            // As the account's list says then.
            let read = room(key, &format!("room {key}"), 0, 0);
            workspace.update(cx, |ws, _| {
                let model = ws.accounts.first_mut().expect("one account");
                for held in &mut model.rooms {
                    if held.room == read.room {
                        *held = read.clone();
                    }
                }
            });
        }
    }
    act(cx, MarkAllRead);
    let task = cx.update(|_, cx| Some(workspace.read(cx).tasks_snap().tasks.first()?.id));
    act(cx, task_actions::TryAgain { task });
    let rest = asked(marks).pop().expect("asked again, with no question");
    let mut of: Vec<RoomKey> = rest.rooms.iter().map(|read| read.room).collect();
    of.sort_by_key(|room| room.0);
    let mut left = vec![second, others[0], others[1]];
    left.sort_by_key(|room| room.0);
    assert_eq!(of, left);
    assert_eq!(tasks(&workspace, cx), Vec::<String>::new(), "in its place");
    // The question from before it began cannot start a second one beside it.
    act(cx, ConfirmMarkAll);
    assert!(asked(marks).is_empty());
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: the rooms are being marked read")
    );
    answer(rest, |_| Some(all_read()));
    cx.run_until_parked();
}

/// While marking several accounts' rooms read is paused no account begins its
/// turn and nothing is awaited, and after a cancel, or once one of the
/// accounts is removed, none does.
#[gpui::test]
fn a_paused_mark_gives_no_account_its_turn(cx: &mut TestAppContext) {
    for then in ["goes on", "is cancelled", "loses an account"] {
        let (handles, marks) = accounts(2);
        let (workspace, cx) = workspace_of(cx, handles);
        act(cx, OpenInbox);
        many(&workspace, cx, (0, 1, 10));
        many(&workspace, cx, (1, 31, 10));
        act(cx, MarkAllRead);
        act(cx, ConfirmMarkAll);
        let mut runs: Vec<MarkRead> = marks.iter().flat_map(asked).collect();
        wait(cx, FAN_OUT_MAX_GAP_MS);
        let first = runs.iter_mut().position(told).expect("one has its turn");
        let first = runs.remove(first);
        let mut second = runs.pop().expect("two accounts");
        act(cx, task_actions::Open);
        act(cx, task_actions::TogglePause::default());
        assert_eq!(tasks(&workspace, cx), ["paused: 0, 0, 0 of 20"]);
        let held = |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).tasks.held());
        assert_eq!(held(cx), 2, "both accounts' work rests");
        answer(first, |_| Some(all_read()));
        wait(cx, 3 * FAN_OUT_MAX_GAP_MS);
        assert_eq!(tasks(&workspace, cx), ["paused: 10, 0, 0 of 20"]);
        assert_eq!(held(cx), 1);
        assert!(!told(&mut second), "it is paused");
        if then == "goes on" {
            act(cx, task_actions::TogglePause::default());
            assert!(told(&mut second));
            answer(second, |_| Some(all_read()));
            cx.run_until_parked();
            assert_eq!(tasks(&workspace, cx), ["done: 20, 0, 0 of 20"]);
            continue;
        }
        if then == "is cancelled" {
            act(cx, task_actions::Cancel::default());
        } else {
            // The one whose turn it is not.
            let of = usize::from(second.rooms.first().is_some_and(|read| read.room.0 > 30));
            workspace.update(cx, |ws, cx| ws.account_removed(1 - of, cx));
            cx.run_until_parked();
        }
        let turn = second.turn.as_mut().expect("it has turns");
        assert_eq!(turn.try_recv(), Err(oneshot::error::TryRecvError::Closed));
        for place in 0..10 {
            answer_one(&second, place, Err(NotRead::Stopped));
        }
        drop(second);
        cx.run_until_parked();
        assert_eq!(
            tasks(&workspace, cx),
            ["cancelled: 10, 0, 10 of 20"],
            "{then}"
        );
    }
}

/// Of an account that was removed nothing is left: not its rooms, its
/// messages, its place in the open question or its texts, and its late
/// answer changes nothing.
#[gpui::test]
fn a_removed_account_leaves_nothing_behind(cx: &mut TestAppContext) {
    let (handles, marks) = accounts(2);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    list(&workspace, cx, 0, vec![room(1, "general", 1, 0)]);
    list(&workspace, cx, 1, vec![room(3, "garden", 1, 0)]);
    arrive(&workspace, cx, 0, message(1, 10, "kept"));
    arrive(&workspace, cx, 1, message(3, 11, "gone"));
    act(cx, SelectLast);
    act(cx, MarkReadAction::default());
    act(cx, MarkAllRead);
    workspace.update(cx, |ws, cx| {
        ws.account_removed(1, cx);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(rows(&workspace, cx), ["1 room general", "  kept"]);
    let left = inbox(&workspace, cx);
    assert_eq!((left.waiting, left.asking), (1, Some(1)));
    cx.update(|_, cx| {
        let inbox = &workspace.read(cx).inbox;
        assert!(inbox.holds_nothing_of(1), "texts, receipts and marks");
    });
    for run in marks.iter().flat_map(asked) {
        answer(run, |_| Some(vec![(ReadPart::Whole, NOON + 11)]));
    }
    cx.run_until_parked();
    assert!(cx.update(|_, cx| workspace.read(cx).inbox.holds_nothing_of(1)));
}

/// A room or an account muted for a while (D340) leaves the inbox, and is
/// back with what it missed once the mute is taken off.
#[gpui::test]
fn what_is_muted_for_a_while_is_left_out(cx: &mut TestAppContext) {
    let (handles, _) = accounts(1);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    let rooms = vec![room(1, "general", 1, 0), room(2, "garden", 1, 0)];
    list(&workspace, cx, 0, rooms);
    arrive(&workspace, cx, 0, message(1, 10, "kept"));
    arrive(&workspace, cx, 0, message(2, 9, "beside it"));
    let mute = |cx: &mut VisualTestContext, account, rooms| {
        workspace.update(cx, |ws, cx| {
            let mutes = Mutes { account, rooms };
            ws.account_event(0, AccountEvent::Mutes(mutes), cx);
        });
        cx.run_until_parked();
    };
    mute(cx, None, vec![(RoomKey(1), Mute::Always)]);
    assert_eq!(rows(&workspace, cx), ["1 room garden", "  beside it"]);
    assert_eq!(inbox(&workspace, cx).waiting, 1);
    mute(cx, Some(Mute::Always), Vec::new());
    assert_eq!(rows(&workspace, cx), Vec::<String>::new());
    mute(cx, None, Vec::new());
    assert_eq!(
        rows(&workspace, cx),
        ["1 room general", "  kept", "1 room garden", "  beside it"]
    );
}

/// D500: a room's level says what waits in it. One muted by its level is
/// left out, and one that another client muted is there again, with what
/// notified, once kyubi sets it to more. At mentions and keywords an
/// ordinary message that notified before is left out, and a keyword stays.
#[gpui::test]
fn a_room_s_level_says_what_waits(cx: &mut TestAppContext) {
    let (handles, _marks) = accounts(1);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    let rooms = vec![room(1, "general", 5, 0), room(2, "random", 4, 0)];
    list(&workspace, cx, 0, rooms);
    let mut keyword = message(1, 11, "keyword");
    keyword.loud = true;
    arrive(&workspace, cx, 0, keyword);
    arrive(&workspace, cx, 0, message(2, 10, "ordinary"));
    workspace.update(cx, |ws, cx| {
        let silenced = RoomActivity {
            at: NOON,
            silenced: true,
        };
        let muted = AccountEvent::Activity(vec![(RoomKey(2), silenced)]);
        ws.account_event(0, muted, cx);
    });
    cx.run_until_parked();
    let general = ["1 room general", "  keyword"];
    let random = ["1 room random", "  ordinary"];
    assert_eq!(rows(&workspace, cx), general, "no level is known yet");
    for (levels, listed) in [
        ([Level::Mentions, Level::All], [general, random].concat()),
        ([Level::Mute, Level::All], random.to_vec()),
        ([Level::All, Level::Mute], general.to_vec()),
        ([Level::Quiet, Level::Mentions], general.to_vec()),
        ([Level::All, Level::All], [general, random].concat()),
    ] {
        let from = LevelFrom::Room;
        let told = [1, 2].map(RoomKey).into_iter().zip(levels);
        let told = told.map(|(room, level)| (room, RoomLevel { level, from }));
        workspace.update(cx, |ws, cx| {
            ws.account_event(0, AccountEvent::Levels(told.collect()), cx);
        });
        cx.run_until_parked();
        let mut shown = rows(&workspace, cx);
        // Which room comes first is not what this asks.
        if shown.len() == 4 && shown[0] != general[0] {
            shown.rotate_left(2);
        }
        assert_eq!(shown, listed);
    }
}

/// D506: a message to everyone says so, and is listed as a mention or as an
/// ordinary message as its room's setting says, also when that changes. One
/// that names the user is a mention either way.
#[gpui::test]
fn a_message_to_everyone_is_told_apart(cx: &mut TestAppContext) {
    let (handles, _marks) = accounts(1);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    list(&workspace, cx, 0, vec![room(1, "general", 3, 2)]);
    let mut to_all = message(1, 11, "to all");
    (to_all.loud, to_all.push_highlight, to_all.everyone) = (true, true, true);
    let mut to_user = message(1, 12, "to the user");
    (to_user.loud, to_user.push_highlight) = (true, true);
    arrive(&workspace, cx, 0, to_all);
    arrive(&workspace, cx, 0, to_user);
    let said = |cx: &mut VisualTestContext| -> Vec<(String, bool, bool)> {
        let rows = inbox(&workspace, cx).rows.into_iter();
        rows.filter(|row| row.kind == "message")
            .map(|row| (row.text.unwrap_or_default(), row.mention, row.everyone))
            .collect()
    };
    let label = |cx: &mut VisualTestContext| {
        workspace.read_with(cx, |ws, _| {
            let line = ws.inbox.lines.iter().copied();
            let labels = line.filter_map(|line| Some(ws.inbox_message_row(1, line)?.0));
            labels.collect::<Vec<_>>().join("\n")
        })
    };
    let to_user = ("to the user".to_owned(), true, false);
    let to_all = |mention| ("to all".to_owned(), mention, true);
    let level_is = |cx: &mut VisualTestContext, level| {
        let from = LevelFrom::Room;
        let levels = vec![(RoomKey(1), RoomLevel { level, from })];
        tell(&workspace, cx, 0, AccountEvent::Levels(levels));
    };
    level_is(cx, Level::Mentions);
    assert_eq!(said(cx), [to_user.clone(), to_all(true)]);
    let text = label(cx);
    assert_eq!(text.matches("mentions you").count(), 1, "{text}");
    assert_eq!(text.matches("to everyone").count(), 1, "{text}");

    tell(
        &workspace,
        cx,
        0,
        AccountEvent::RoomMentions(vec![RoomKey(1)]),
    );
    assert_eq!(
        said(cx),
        std::slice::from_ref(&to_user),
        "no level lets it through"
    );
    level_is(cx, Level::All);
    assert_eq!(said(cx), [to_user.clone(), to_all(false)]);
    tell(&workspace, cx, 0, AccountEvent::RoomMentions(Vec::new()));
    assert_eq!(said(cx), [to_user, to_all(true)]);
}

/// A row that left since it was drawn is not acted on through the one that
/// took its place.
#[gpui::test]
fn what_took_a_rows_place_is_not_opened(cx: &mut TestAppContext) {
    let (handles, marks) = accounts(1);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    let both = || vec![room(1, "general", 1, 0), room(2, "garden", 1, 0)];
    list(&workspace, cx, 0, both());
    let general = cx.update(|_, cx| workspace.read(cx).interned_context(0, RoomKey(1)));
    let pick = Select {
        room: general,
        ..Select::default()
    };
    act(cx, pick.clone());
    // Read elsewhere, and acted on before the next frame.
    let read = |ws: &mut Workspace, cx: &mut gpui::Context<'_, Workspace>| {
        let values: Vector<RoomEntry> = [room(1, "general", 0, 0), room(2, "garden", 1, 0)]
            .into_iter()
            .collect();
        let rooms = AccountEvent::Rooms(vec![VectorDiff::Reset { values }]);
        ws.account_event(0, rooms, cx);
    };
    workspace.update(cx, |ws, cx| {
        read(ws, cx);
        ws.mark_inbox_read(None, cx);
    });
    cx.run_until_parked();
    assert!(marks.iter().all(|marks| asked(marks).is_empty()));

    list(&workspace, cx, 0, both());
    workspace.update(cx, |ws, cx| read(ws, cx));
    act(cx, pick);
    act(cx, OpenSelected);
    assert_eq!(shown(&workspace, cx), None);
}

/// `notifications::OpenNextUnread` goes from room to room, the one with a
/// mention first, and never opens the one in view again.
#[gpui::test]
fn the_next_unread_room_opens_from_anywhere(cx: &mut TestAppContext) {
    let (handles, _) = accounts(2);
    let (workspace, cx) = workspace_of(cx, handles);
    list(&workspace, cx, 0, vec![room(1, "general", 2, 0)]);
    list(&workspace, cx, 1, vec![room(3, "garden", 1, 1)]);
    act(cx, OpenNextUnread);
    assert_eq!(shown(&workspace, cx), Some((1, 3)));
    act(cx, OpenNextUnread);
    assert_eq!(shown(&workspace, cx), Some((0, 1)));
    list(&workspace, cx, 1, vec![room(3, "garden", 0, 0)]);
    act(cx, OpenNextUnread);
    assert_eq!(shown(&workspace, cx), Some((0, 1)));
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("No other room is unread")
    );
}

/// The mouse does what the keys do: the status line's button opens the
/// inbox, a click on a message opens its room, and the button on a room's
/// line marks it read without opening it.
#[gpui::test]
fn it_works_by_mouse_alone(cx: &mut TestAppContext) {
    let (handles, marks) = accounts(1);
    let (workspace, cx) = workspace_in(cx, handles, KeymapPreset::Kyubi);
    list(&workspace, cx, 0, vec![room(1, "general", 1, 0)]);
    arrive(&workspace, cx, 0, message(1, 10, "here"));
    let press = |cx: &mut VisualTestContext, id: String| {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let place = cx.update(|window, cx| {
            let drawn = crate::a11y::Pressables::drawn(window, cx);
            drawn
                .iter()
                .find(|pressed| pressed.id.as_ref() == id)
                .map(|pressed| pressed.bounds.center())
        });
        cx.simulate_click(place.expect("it is drawn"), Modifiers::default());
        cx.run_until_parked();
    };
    press(cx, "kyubi.status.inbox".to_owned());
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    assert_eq!(rows(&workspace, cx), ["1 room general", "  here"]);

    let key = cx
        .update(|_, cx| workspace.read(cx).interned_context(0, RoomKey(1)))
        .expect("the room was drawn");
    let id = format!("kyubi.panel.notifications.{panel}.room.{key}.mark_read");
    press(cx, id);
    assert_eq!(asked(marks.first().expect("one account")).len(), 1);
    assert_eq!(shown(&workspace, cx), None, "it opens nothing");

    press(cx, format!("kyubi.panel.notifications.{panel}.message.1"));
    assert_eq!(shown(&workspace, cx), Some((0, 1)));
    let writing = cx.update(|window, cx| {
        let ws = workspace.read(cx);
        let composer = ws.composers.get(&ws.layout.focused_panel().raw());
        composer.is_some_and(|c| c.read(cx).focus_handle(cx).is_focused(window))
    });
    assert!(writing, "the room is ready to type in");
}

/// The room of the selected row can be muted from the inbox, a message's
/// as well as a room's own. An invitation's cannot: it is not joined.
#[gpui::test]
fn the_selected_rows_room_is_muted(cx: &mut TestAppContext) {
    let (handles, _) = accounts(1);
    let (workspace, cx) = vim_workspace_of(cx, handles);
    act(cx, OpenInbox);
    let mut invited = room(4, "book club", 0, 0);
    invited.membership = Membership::Invited;
    list(&workspace, cx, 0, vec![room(1, "general", 1, 0), invited]);
    arrive(&workspace, cx, 0, message(1, 10, "first"));
    let titled = |cx: &mut VisualTestContext| {
        cx.simulate_keystrokes("space q m");
        cx.run_until_parked();
        let open = cx.update(|_, cx| workspace.read(cx).quiet_snap(cx).dialog);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        open.map(|dialog| dialog.title)
    };

    cx.simulate_keystrokes("g g");
    for row in ["the room's", "the message's"] {
        assert_eq!(titled(cx).as_deref(), Some("Mute general"), "{row}");
        cx.simulate_keystrokes("j");
    }
    cx.simulate_keystrokes("]");
    assert_eq!(titled(cx), None);
    let refused = "Refused: you have not joined this room";
    assert_eq!(status(&workspace, cx).as_deref(), Some(refused));
}

/// Rows 6 and 7 of room 1's timeline.
fn two_rows() -> AccountEvent {
    let values: Vector<TimelineRow> = [html_row(6, "before", ""), html_row(7, "here", "")]
        .into_iter()
        .collect();
    AccountEvent::Timeline {
        room: RoomKey(1),
        diffs: vec![VectorDiff::Reset { values }],
        carried: Vec::new(),
    }
}

/// The row selected in the focused timeline.
fn selected_row(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<RowKey> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel().raw();
        ws.timeline_ui.get(&panel).and_then(|ui| ui.selected)
    })
}

/// Five messages stand under a room's line, and a row says how many more
/// there are. It lists them, by `enter` on it or `e` in the room, and the
/// newest alone again.
#[gpui::test]
fn the_rest_of_a_rooms_messages_come_on_demand(cx: &mut TestAppContext) {
    let (handles, _) = accounts(1);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    list(&workspace, cx, 0, vec![room(1, "general", 7, 0)]);
    for id in 10..17 {
        arrive(&workspace, cx, 0, message(1, id, &format!("m{id}")));
    }
    let few = [
        "1 room general",
        "  m16",
        "  m15",
        "  m14",
        "  m13",
        "  m12",
        "1 more general",
    ];
    assert_eq!(rows(&workspace, cx), few);
    let last = |cx: &mut VisualTestContext| {
        let snap = inbox(&workspace, cx);
        (
            snap.rows.len(),
            snap.rows.last().and_then(|row| row.text.clone()),
        )
    };
    assert_eq!(last(cx), (7, Some("Show 2 more".to_owned())));
    cx.simulate_keystrokes("shift-g enter");
    cx.run_until_parked();
    assert_eq!(last(cx), (9, Some("Show fewer".to_owned())));
    assert_eq!(shown(&workspace, cx), None, "it opens nothing");
    cx.simulate_keystrokes("g g e");
    cx.run_until_parked();
    assert_eq!(rows(&workspace, cx), few);
}

/// D434: a message found after the start is listed and not notified of. The
/// inbox says how many rooms are still to be looked through, offers to look
/// further where a look ended early, and asks the account once. The offer
/// goes when nothing is left, or a receipt covers what was not looked at.
#[gpui::test]
fn what_waited_before_the_start_is_looked_for(cx: &mut TestAppContext) {
    let late = Late::new();
    let handle: Arc<dyn AccountHandle> = Arc::<Late>::clone(&late);
    let (workspace, cx) = workspace_of(cx, vec![handle]);
    act(cx, OpenInbox);
    list(&workspace, cx, 0, vec![room(1, "general", 3, 0)]);
    let level = RoomLevel {
        level: Level::All,
        from: LevelFrom::Room,
    };
    tell(
        &workspace,
        cx,
        0,
        AccountEvent::Levels(vec![(RoomKey(1), level)]),
    );
    let looks = |cx: &mut VisualTestContext, event| {
        tell(&workspace, cx, 0, AccountEvent::Looks(event));
    };
    let looked = |further| LookEvent::Looked {
        room: RoomKey(1),
        further,
    };
    looks(cx, LookEvent::Waiting(2));
    assert_eq!(inbox(&workspace, cx).to_look, 2);
    let found = AccountEvent::Unread(Box::new(message(1, 10, "waited")));
    tell(&workspace, cx, 0, found);
    looks(cx, looked(Some(NOON + 10)));
    looks(cx, LookEvent::Waiting(0));
    assert_eq!(inbox(&workspace, cx).to_look, 0);
    let offered = ["1 room general", "  waited", "1 older general"];
    assert_eq!(rows(&workspace, cx), offered);
    let posted = cx.update(|_, cx| workspace.read(cx).notifier.opens(None));
    assert_eq!(posted, None, "no notification of what waited");

    cx.simulate_keystrokes("shift-g enter o");
    cx.run_until_parked();
    let asked = std::mem::take(&mut *late.looks.lock().unwrap_or_else(PoisonError::into_inner));
    let asked: Vec<_> = asked.iter().map(|look| look.room).collect();
    assert_eq!(asked, [RoomKey(1)], "once");
    looks(cx, looked(None));
    assert_eq!(rows(&workspace, cx), offered[..2]);

    let read = |at| AccountEvent::ReadUpTo {
        room: RoomKey(1),
        part: ReadPart::Main,
        at,
    };
    looks(cx, looked(Some(NOON + 5)));
    tell(&workspace, cx, 0, read(NOON + 4));
    assert_eq!(rows(&workspace, cx), offered);
    tell(&workspace, cx, 0, read(NOON + 5));
    assert_eq!(rows(&workspace, cx), offered[..2]);
}

/// Bug B1431: a room that was not looked through has no place in the inbox
/// while its account counts nothing there that notifies, and one that counts
/// messages but no mention has none under Mentions.
#[gpui::test]
fn a_room_that_may_have_older_messages_is_not_listed_for_that(cx: &mut TestAppContext) {
    let late = Late::new();
    let handle: Arc<dyn AccountHandle> = Arc::<Late>::clone(&late);
    let (workspace, cx) = workspace_of(cx, vec![handle]);
    act(cx, OpenInbox);
    let both = vec![room(1, "general", 5, 0), room(2, "loud", 3, 0)];
    list(&workspace, cx, 0, both);
    let from = LevelFrom::Room;
    let told = [(1, Level::Mentions), (2, Level::All)]
        .map(|(key, level)| (RoomKey(key), RoomLevel { level, from }));
    tell(&workspace, cx, 0, AccountEvent::Levels(told.to_vec()));
    for key in [1, 2] {
        let looked = LookEvent::Looked {
            room: RoomKey(key),
            further: Some(NOON),
        };
        tell(&workspace, cx, 0, AccountEvent::Looks(looked));
    }
    let unchecked = "1 room was not checked further back";
    let listed = ["1 room loud", "1 older loud", unchecked];
    assert_eq!(rows(&workspace, cx), listed);
    act(
        cx,
        SetFilter {
            filter: FilterArg::Mentions,
        },
    );
    cx.run_until_parked();
    // Neither has a row now, so the line is about both.
    let both = "2 rooms were not checked further back";
    assert_eq!(rows(&workspace, cx), [both]);
}

/// A room's line opens at its unread mention, and at its newest message
/// where it has none.
#[gpui::test]
fn a_heading_opens_at_the_mention(cx: &mut TestAppContext) {
    let late = Late::new();
    let handle: Arc<dyn AccountHandle> = Arc::<Late>::clone(&late);
    let (workspace, cx) = workspace_of(cx, vec![handle]);
    act(cx, OpenInbox);
    list(&workspace, cx, 0, vec![room(1, "general", 3, 1)]);
    let target = |cx: &mut VisualTestContext| {
        cx.simulate_keystrokes("g g p");
        cx.run_until_parked();
        cx.update(|_, cx| workspace.read(cx).landing_at().map(|to| to.event.id))
    };
    arrive(&workspace, cx, 0, message(1, 10, "one"));
    arrive(&workspace, cx, 0, message(1, 12, "three"));
    assert_eq!(target(cx), Some(12));
    let mut mention = message(1, 11, "two");
    mention.push_highlight = true;
    arrive(&workspace, cx, 0, mention);
    assert_eq!(target(cx), Some(11));
}

/// D435: until the message is in view, the room it is in sends no receipt
/// for the newest one, which nobody asked for.
#[gpui::test]
fn no_receipt_goes_out_on_the_way_to_a_message(cx: &mut TestAppContext) {
    let late = Late::new();
    let handle: Arc<dyn AccountHandle> = Arc::<Late>::clone(&late);
    let (workspace, cx) = workspace_of(cx, vec![handle]);
    act(cx, OpenInbox);
    list(&workspace, cx, 0, vec![room(1, "general", 1, 0)]);
    arrive(&workspace, cx, 0, message(1, 10, "here"));
    cx.simulate_keystrokes("j enter");
    cx.run_until_parked();
    tell(&workspace, cx, 0, two_rows());
    let reads = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let focused = workspace.read(cx).focused_context();
            focused.expect("the room is open").at_tail
        })
    };
    assert!(!reads(cx), "on the way");
    let _told = late.question().send(Some(LinkedEvent::Row(RowKey(7))));
    cx.run_until_parked();
    assert_eq!(selected_row(&workspace, cx), Some(RowKey(7)));
    assert!(reads(cx), "there");
}

/// An account that is not connected.
struct Resting(AcctId);

impl AccountHandle for Resting {
    fn acct(&self) -> AcctId {
        self.0
    }

    fn command(&self, _: Command) -> Result<(), ActorGone> {
        Err(ActorGone)
    }

    fn busy(&self) -> usize {
        0
    }
}

/// D594: a message of an account that was paused since is not looked for,
/// and the status bar says why.
#[gpui::test]
fn a_message_of_a_paused_account_is_not_looked_for(cx: &mut TestAppContext) {
    let handle: Arc<dyn AccountHandle> = Arc::new(Resting(AcctId::new_random()));
    let (workspace, cx) = workspace_of(cx, vec![handle]);
    act(cx, OpenInbox);
    list(&workspace, cx, 0, vec![room(1, "general", 1, 0)]);
    arrive(&workspace, cx, 0, message(1, 10, "here"));
    cx.simulate_keystrokes("j enter");
    cx.run_until_parked();
    let (at, said) = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let said = ws.status.as_ref().map(|line| line.text().to_string());
        (ws.landing_at(), said)
    });
    assert_eq!(at, None);
    assert!(said.is_some_and(|said| said.contains("not connected")));
}

/// A hundred rows of the room, the message among the oldest.
fn many_rows() -> AccountEvent {
    let rows = (1..=100).map(|key| html_row(key, &format!("message {key}"), ""));
    AccountEvent::Timeline {
        room: RoomKey(1),
        diffs: vec![VectorDiff::Reset {
            values: rows.collect(),
        }],
        carried: Vec::new(),
    }
}

/// Whether the focused panel would send a receipt for its newest row.
fn reads_the_newest(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| {
        let focused = workspace.read(cx).focused_context();
        focused.expect("a room is open").at_tail
    })
}

/// D435: a message further back is brought into view, and the room does not
/// read as read to its end after it.
#[gpui::test]
fn a_room_opened_at_an_older_message_is_not_read_to_its_end(cx: &mut TestAppContext) {
    let late = Late::new();
    let handle: Arc<dyn AccountHandle> = Arc::<Late>::clone(&late);
    let (workspace, cx) = workspace_of(cx, vec![handle]);
    act(cx, OpenInbox);
    list(&workspace, cx, 0, vec![room(1, "general", 1, 0)]);
    arrive(&workspace, cx, 0, message(1, 10, "here"));
    cx.simulate_keystrokes("j enter");
    cx.run_until_parked();
    tell(&workspace, cx, 0, many_rows());
    let _told = late.question().send(Some(LinkedEvent::Row(RowKey(4))));
    cx.run_until_parked();
    assert_eq!(selected_row(&workspace, cx), Some(RowKey(4)));
    assert!(cx.update(|_, cx| workspace.read(cx).landing_at().is_none()));
    assert!(!reads_the_newest(&workspace, cx));
}

/// The same where the rows and the answer are here before the new panel is
/// laid out: it does not start at its end.
#[gpui::test]
fn a_split_at_an_older_message_starts_there(cx: &mut TestAppContext) {
    let late = Late::new();
    let handle: Arc<dyn AccountHandle> = Arc::<Late>::clone(&late);
    let (workspace, cx) = workspace_of(cx, vec![handle]);
    list(&workspace, cx, 0, vec![room(1, "general", 1, 0)]);
    tell(&workspace, cx, 0, many_rows());
    act(cx, OpenInbox);
    arrive(&workspace, cx, 0, message(1, 10, "here"));
    cx.simulate_keystrokes("j");
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        ws.split_inbox_row(SplitArg::Right, window, cx);
        assert!(ws.landing_at().is_some(), "on the way");
        ws.found_at_once(RowKey(4), window, cx);
        assert!(ws.landing_at().is_some(), "nothing is laid out yet");
    });
    cx.run_until_parked();
    assert_eq!(selected_row(&workspace, cx), Some(RowKey(4)));
    assert!(cx.update(|_, cx| workspace.read(cx).landing_at().is_none()));
    assert!(!reads_the_newest(&workspace, cx));
}

/// Whoever goes elsewhere while a message is looked for is not brought back:
/// the late answer opens and selects nothing, and the room sends receipts
/// again.
#[gpui::test]
fn going_elsewhere_calls_the_way_to_a_message_off(cx: &mut TestAppContext) {
    let late = Late::new();
    let handle: Arc<dyn AccountHandle> = Arc::<Late>::clone(&late);
    let (workspace, cx) = workspace_of(cx, vec![handle]);
    act(cx, OpenInbox);
    let both = vec![room(1, "general", 1, 0), room(2, "garden", 0, 0)];
    list(&workspace, cx, 0, both);
    arrive(&workspace, cx, 0, message(1, 10, "far back"));
    cx.simulate_keystrokes("j enter");
    cx.run_until_parked();
    let first = late.question();
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(2), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    assert!(first.is_closed(), "nobody waits for the answer any more");
    let _late = first.send(Some(LinkedEvent::NotLoaded(1)));
    cx.run_until_parked();
    let panels =
        |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).layout.panels().len());
    let open = panels(cx);
    let asked = std::mem::take(&mut *late.asked.lock().unwrap_or_else(PoisonError::into_inner));
    for question in asked {
        let _told = question.send(Some(LinkedEvent::NotLoaded(1)));
    }
    cx.run_until_parked();
    assert_eq!(shown(&workspace, cx), Some((0, 2)));
    assert_eq!(panels(cx), open);
    assert!(cx.update(|_, cx| workspace.read(cx).landing_at().is_none()));
}

/// A preview shows what the room's timeline can, and opens nothing for a
/// message too far back: it says so.
#[gpui::test]
fn a_preview_opens_nothing_for_a_message_far_back(cx: &mut TestAppContext) {
    let (handles, _) = accounts(1);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    list(&workspace, cx, 0, vec![room(1, "general", 1, 0)]);
    arrive(&workspace, cx, 0, message(1, 66, "far back"));
    cx.simulate_keystrokes("j p");
    cx.run_until_parked();
    let said = "That message is too far back to show in the preview";
    assert_eq!(status(&workspace, cx).as_deref(), Some(said));
    let kinds = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panels = ws.layout.panels().into_iter();
        panels.map(|panel| ws.panel_kind(panel)).collect::<Vec<_>>()
    });
    let focused = |kind: &PanelKind| matches!(kind, PanelKind::Event(..));
    assert!(!kinds.iter().any(focused), "{kinds:?}");
    act(cx, OpenSelected);
    let opened = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    });
    assert!(focused(&opened), "{opened:?}");
}

/// A desktop notification opens its message, as the inbox does.
#[gpui::test]
fn a_notification_opens_its_message(cx: &mut TestAppContext) {
    let (handles, _) = accounts(1);
    let (workspace, cx) = workspace_of(cx, handles);
    list(&workspace, cx, 0, vec![room(1, "general", 1, 0)]);
    let mut facts = message(1, 10, "here");
    facts.settings.enabled = true;
    arrive(&workspace, cx, 0, facts);
    act(cx, OpenNotification::default());
    tell(&workspace, cx, 0, two_rows());
    assert_eq!(shown(&workspace, cx), Some((0, 1)));
    assert_eq!(selected_row(&workspace, cx), Some(RowKey(7)));
}

/// What a room that was muted since holds makes room in a full inbox before
/// anything that waits.
#[gpui::test]
fn a_muted_rooms_messages_make_room_first(cx: &mut TestAppContext) {
    let (handles, _) = accounts(1);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    let rooms = vec![room(1, "general", 1, 0), room(2, "garden", 1, 0)];
    list(&workspace, cx, 0, rooms);
    arrive(&workspace, cx, 0, message(2, 1, "the oldest"));
    let mutes = Mutes {
        account: None,
        rooms: vec![(RoomKey(1), Mute::Always)],
    };
    tell(&workspace, cx, 0, AccountEvent::Mutes(mutes));
    workspace.update(cx, |ws, cx| {
        for id in 0..500 {
            let facts = Box::new(message(1, 10 + id, "muted"));
            ws.account_event(0, AccountEvent::Unread(facts), cx);
        }
    });
    cx.run_until_parked();
    assert_eq!(rows(&workspace, cx), ["1 room garden", "  the oldest"]);
}
