// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the inbox (`inbox.rs`, D430, D431): it opens as a tab of
//! the bottom dock; it lists the unread rooms of every account with the
//! messages that notified, invitations first; what was read, here or
//! elsewhere, and what was deleted leaves it; opening a row opens its room
//! at the message; marking read asks the room's own account alone, and
//! marking all asks first and lets the accounts take turns.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use eyeball_im::{Vector, VectorDiff};
use gpui::{Entity, Focusable as _, Modifiers, TestAppContext, VisualTestContext};
use kyubi_core::layout::Region;
use kyubi_core::levels::{Level, LevelFrom, RoomLevel};
use kyubi_core::notify::{ContentLevel, NotifySettings, SharedEvent};
use kyubi_core::quiet::Mute;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command};
use kyubi_matrix::account::links::{LinkCommand, LinkedEvent};
use kyubi_matrix::account::mark_read::{MarkRead, Marked};
use kyubi_matrix::account::notify::{NotifyFacts, ReadPart};
use kyubi_matrix::account::quiet::Mutes;
use kyubi_matrix::account::rows::{
    Membership, RoomActivity, RoomEntry, RoomKey, RowContent, RowKey, TimelineRow,
};
use kyubi_matrix::account::threads::{ThreadCommand, ThreadKey};
use kyubi_matrix::key_pool::FAN_OUT_MAX_GAP_MS;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::KeymapPreset;
use tokio::sync::oneshot;

use super::super::inbox::InboxSnap;
use super::super::quiet::NO_HOURS;
use super::super::stage_tests::{Config, connect, show, staged};
use super::super::{PanelKind, Workspace};
use super::rich::html_row;
use super::{message_row, model, vim_workspace_of, workspace_in, workspace_of};
use crate::notify::actions::{
    ConfirmMarkAll, FilterArg, MarkAllRead, MarkRead as MarkReadAction, OpenInbox, OpenNextUnread,
    OpenSelected, PreviewSelected, Select, SelectLast, SetFilter, SplitArg, SplitSelected,
    ToggleRead,
};
use crate::snapshot::ModelSnap;
use crate::views::ViewKind;

/// A time every message here is near, in milliseconds.
const NOON: u64 = 1_766_000_000_000;

/// The marks an actor was asked for, oldest first.
type Marks = Arc<Mutex<Vec<MarkRead>>>;

/// An actor that keeps the marks it is asked for. It says of every event
/// that it is row 7 of its room's timeline, but of event 66 that the
/// timeline does not hold it, and that the thread of every root is 5.
struct Marking {
    acct: AcctId,
    marks: Marks,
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
                let _told = done.send(Some(match event.id {
                    66 => LinkedEvent::NotLoaded(1),
                    _ => LinkedEvent::Row(RowKey(7)),
                }));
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
/// answer.
struct Late {
    acct: AcctId,
    asked: Mutex<Vec<oneshot::Sender<Option<LinkedEvent>>>>,
}

impl AccountHandle for Late {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::Links(LinkCommand::Locate { done, .. }) = command {
            self.asked
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(done);
        }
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
            read: read(room),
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
        sender: 500,
        encrypted: false,
        push_notify: true,
        push_highlight: false,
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
/// lists every account's unread rooms once there are some: an invitation,
/// then the room with a mention, then the others, each with its messages,
/// newest first. A read room is not listed.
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

    let mut invited = room(4, "book club", 0, 0);
    invited.membership = Membership::Invited;
    list(
        &workspace,
        cx,
        0,
        vec![room(1, "general", 2, 0), room(2, "quiet", 0, 0)],
    );
    list(&workspace, cx, 1, vec![room(3, "garden", 1, 1), invited]);
    arrive(&workspace, cx, 0, message(1, 10, "first"));
    arrive(&workspace, cx, 0, message(1, 11, "second\nline"));
    let mut mention = message(3, 12, "you there?");
    mention.push_highlight = true;
    arrive(&workspace, cx, 1, mention);

    assert_eq!(
        rows(&workspace, cx),
        [
            "2 invitation book club",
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
    cx.simulate_keystrokes("[");
    cx.run_until_parked();
    assert_eq!(inbox(&workspace, cx).filter, "all", "the key turns back");
}

/// What the account read on another device, and what was deleted, leaves
/// the inbox; a receipt that came before the message it covers counts too.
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

    // The receipt covers a message that arrives after it.
    tell(&workspace, cx, 0, read(NOON + 13));
    arrive(&workspace, cx, 0, message(1, 13, "four"));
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
    let late = Arc::new(Late {
        acct: AcctId::new_random(),
        asked: Mutex::default(),
    });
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
    let asked = std::mem::take(&mut *late.asked.lock().unwrap_or_else(PoisonError::into_inner));
    assert_eq!(asked.len(), 1);
    for done in asked {
        let _told = done.send(Some(LinkedEvent::NotLoaded(1)));
    }
    cx.run_until_parked();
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
/// a mention, though the first has read it.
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
        ["1 room general", "  for one", "2 room general"]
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
    let garden = cx.update(|_, cx| workspace.read(cx).interned_context(0, RoomKey(2)));
    act(
        cx,
        Select {
            room: garden,
            message: None,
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
        ["2 room garden", "  later", "  a later reply"]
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
    assert_eq!(rooms, [vec![1, 2], vec![3]]);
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
    act(cx, MarkAllRead);
    assert!(inbox(&workspace, cx).asking.is_some(), "and then again");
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
    let mute = |cx: &mut VisualTestContext, account, rooms| {
        workspace.update(cx, |ws, cx| {
            let mutes = Mutes { account, rooms };
            ws.account_event(0, AccountEvent::Mutes(mutes), cx);
        });
        cx.run_until_parked();
    };
    mute(cx, None, vec![(RoomKey(1), Mute::Always)]);
    assert_eq!(rows(&workspace, cx), ["1 room garden"]);
    assert_eq!(inbox(&workspace, cx).waiting, 1);
    mute(cx, Some(Mute::Always), Vec::new());
    assert_eq!(rows(&workspace, cx), Vec::<String>::new());
    mute(cx, None, Vec::new());
    assert_eq!(
        rows(&workspace, cx),
        ["1 room general", "  kept", "1 room garden"]
    );
}

/// D500: a room's level says what waits in it. One muted by its level is
/// left out, and one that another client muted is there again, with what
/// notified, once kyubi sets it to more.
#[gpui::test]
fn a_room_s_level_says_what_waits(cx: &mut TestAppContext) {
    let (handles, _marks) = accounts(1);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    let rooms = vec![room(1, "general", 5, 2), room(2, "random", 4, 0)];
    list(&workspace, cx, 0, rooms);
    workspace.update(cx, |ws, cx| {
        let silenced = RoomActivity {
            at: NOON,
            silenced: true,
        };
        let muted = AccountEvent::Activity(vec![(RoomKey(2), silenced)]);
        ws.account_event(0, muted, cx);
    });
    cx.run_until_parked();
    let general = "1 room general";
    let random = "1 room random";
    assert_eq!(rows(&workspace, cx), [general], "no level is known yet");
    let level_is = |cx: &mut VisualTestContext, levels: [Level; 2]| {
        let from = LevelFrom::Room;
        let told = [1, 2].map(RoomKey).into_iter().zip(levels);
        let told = told.map(|(room, level)| (room, RoomLevel { level, from }));
        workspace.update(cx, |ws, cx| {
            ws.account_event(0, AccountEvent::Levels(told.collect()), cx);
        });
        cx.run_until_parked();
    };
    level_is(cx, [Level::Mentions, Level::All]);
    assert_eq!(rows(&workspace, cx), [general, random]);
    level_is(cx, [Level::Mute, Level::All]);
    assert_eq!(rows(&workspace, cx), [random]);
    level_is(cx, [Level::All, Level::Mute]);
    assert_eq!(rows(&workspace, cx), [general]);
    // What notified stays listed while the room has as much that does.
    level_is(cx, [Level::Mentions, Level::All]);
    arrive(&workspace, cx, 0, message(2, 10, "kept"));
    assert_eq!(rows(&workspace, cx), [general, random, "  kept"]);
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
        message: None,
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
    assert_eq!(titled(cx), None);
    let refused = "Refused: you have not joined this room";
    assert_eq!(status(&workspace, cx).as_deref(), Some(refused));
    for row in ["the room's", "the message's"] {
        cx.simulate_keystrokes("j");
        assert_eq!(titled(cx).as_deref(), Some("Mute general"), "{row}");
    }
}
