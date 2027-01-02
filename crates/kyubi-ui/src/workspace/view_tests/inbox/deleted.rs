// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the accounts' own messages that somebody else deleted (D1081),
//! on the Removals tab (D1247):
//! what the inbox says of them and in which numbers they are, what reads them,
//! and that no receipt is sent for them.

use kyubi_core::inbox::deletions::Deletion;
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::changes::Deleter;
use kyubi_matrix::account::own_deleted::DeletedByOther;
use kyubi_matrix::account::person::CutText;

use super::super::{changes, message_row, source};
use super::*;
use crate::notify::actions::{SetTab, TabArg};
use crate::workspace::people::UNNAMED_PERSON;
use crate::workspace::people::tests::person;

/// What the account was asked for.
#[derive(Default)]
struct Asked {
    /// The deletions seen, by their messages.
    seen: Vec<u64>,
    /// The rooms marked read.
    marked: Vec<RoomKey>,
    /// The messages looked for in their rooms.
    sought: Vec<u64>,
    /// Whether the account is paused, so that nobody hears.
    paused: bool,
}

struct Hand {
    acct: AcctId,
    asked: Arc<Mutex<Asked>>,
}

impl AccountHandle for Hand {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        if asked.paused {
            return Err(ActorGone);
        }
        match command {
            Command::DeletionsSeen(events) => asked.seen.extend(events),
            Command::MarkRead(mark) => asked.marked.extend(mark.rooms.iter().map(|room| room.room)),
            Command::Links(LinkCommand::Locate { event, done, .. }) => {
                asked.sought.push(event.id);
                let _told = done.send(Some(LinkedEvent::Row(RowKey(7))));
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// The warden deleted message `event` of `room`, in the run of deletion
/// `run`.
fn gone(room: u64, event: u64, run: u64, reason: Option<&str>) -> DeletedByOther {
    let shared = |id| SharedEvent { room, id };
    DeletedByOther {
        deletion: Deletion {
            room,
            event,
            deletion: event + 1_000,
            at: NOON + event,
            person: 77,
            reason: reason.map(|_| 0),
            run,
            seen: false,
        },
        event: shared(event),
        run: shared(run),
        by: person(77, Some("Warden"), "@warden:example.org"),
        reason: reason.map(|text| CutText {
            text: text.to_owned(),
            cut: false,
        }),
    }
}

/// A window with one account of two rooms and its open inbox, at the Removals
/// tab.
fn window(
    cx: &mut TestAppContext,
) -> (Entity<Workspace>, Arc<Mutex<Asked>>, &mut VisualTestContext) {
    let asked = Arc::<Mutex<Asked>>::default();
    let handle = Arc::new(Hand {
        acct: AcctId::new_random(),
        asked: Arc::clone(&asked),
    });
    let (workspace, cx) = workspace_of(cx, vec![handle]);
    let tab = TabArg::Removals;
    act(cx, SetTab { tab });
    let rooms = vec![room(1, "general", 0, 0), room(2, "garden", 0, 0)];
    list(&workspace, cx, 0, rooms);
    (workspace, asked, cx)
}

fn deleted(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, list: Vec<DeletedByOther>) {
    tell(workspace, cx, 0, AccountEvent::DeletedByOthers(list));
}

fn asked(asked: &Mutex<Asked>) -> Asked {
    std::mem::take(&mut *asked.lock().unwrap_or_else(PoisonError::into_inner))
}

/// What the rows of such entries say.
fn said(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    let rows = inbox(workspace, cx).rows.into_iter();
    rows.filter(|row| row.kind == "deleted")
        .map(|row| format!("{} {}", row.name, row.text.unwrap_or_default()))
        .collect()
}

/// Each says who, how many and why, under its room, and waits as a message
/// does and not as a mention. Somebody without a name is not named by their
/// user ID.
#[gpui::test]
fn it_says_who_deleted_how_many_and_why(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window(cx);
    let nameless = DeletedByOther {
        by: person(78, None, "@nameless:example.org"),
        ..gone(1, 10, 1_010, None)
    };
    let list = vec![
        gone(2, 22, 1_020, Some("Off\ntopic")),
        gone(2, 21, 1_020, Some("Off\ntopic")),
        gone(2, 20, 1_020, Some("Off\ntopic")),
        nameless,
    ];
    deleted(&workspace, cx, list);
    let two = [
        "Warden deleted 3 of your messages: \u{201c}Off topic\u{201d}".to_owned(),
        format!("{UNNAMED_PERSON} deleted your message: no reason was given"),
    ];
    assert_eq!(said(&workspace, cx), two);
    let snap = inbox(&workspace, cx);
    assert_eq!((snap.waiting, snap.removals), (2, 2));
    assert!(snap.rows.iter().all(|row| !row.mention));
    assert!(!format!("{snap:?}").contains("@nameless"));
    let tab = TabArg::Messages;
    act(cx, SetTab { tab });
    assert_eq!(said(&workspace, cx), Vec::<String>::new());
}

/// Opening one goes to the newest of its messages and reads all of them, and a
/// look at it does not. The next one of that person stands by itself.
#[gpui::test]
fn opening_it_goes_to_the_message_and_reads_it(cx: &mut TestAppContext) {
    let (workspace, hand, cx) = window(cx);
    let list = vec![
        gone(2, 22, 1_021, Some("Spam")),
        gone(2, 21, 1_021, Some("Spam")),
    ];
    deleted(&workspace, cx, list.clone());
    act(cx, SelectLast);
    act(cx, PreviewSelected);
    let looked = asked(&hand);
    assert_eq!((looked.sought, looked.seen), (vec![22], vec![]));
    act(cx, OpenInbox);
    act(cx, SelectLast);
    act(cx, OpenSelected);
    assert_eq!(shown(&workspace, cx), Some((0, 2)));
    let opened = asked(&hand);
    assert_eq!((opened.sought, opened.seen), (vec![22], vec![22, 21]));
    assert_eq!(said(&workspace, cx), Vec::<String>::new());
    assert_eq!(inbox(&workspace, cx).waiting, 0);

    let mut later = list;
    later.insert(0, gone(2, 23, 1_023, Some("Spam")));
    deleted(&workspace, cx, later);
    assert_eq!(
        said(&workspace, cx),
        ["Warden deleted your message: \u{201c}Spam\u{201d}"]
    );
    // The account's list was written before it heard what was seen.
    assert_eq!(asked(&hand).seen.len(), 2);
}

/// Opens an entry whose message stood at row 7 of a room with `value` for
/// `messages.timeline.show_deleted_messages`, before the room's rows are here. Gives
/// the row it selects, and what the status bar says.
fn opened_where(cx: &mut TestAppContext, value: &str) -> (Option<u64>, Option<String>) {
    cx.update(|cx| crate::features::install(Modules::collect(), cx));
    let (workspace, _, cx) = window(cx);
    deleted(&workspace, cx, vec![gone(1, 21, 1_021, Some("Spam"))]);
    act(cx, SelectLast);
    act(cx, OpenSelected);
    assert_eq!(shown(&workspace, cx), Some((0, 1)));
    let value = serde_json::json!(value);
    changes::set(&workspace, cx, vec![("show_deleted_messages", value)]);
    // The newest message is not beside the place: a room that merely opens
    // does not select the row looked for.
    let rows = vec![
        message_row(1, false),
        changes::deleted(7, changes::ME, &Deleter::Other(3), Some("Spam")),
        message_row(8, false),
        message_row(9, false),
    ];
    source::reset(&workspace, cx, rows);
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    (
        changes::selected(&workspace, panel, cx),
        source::status(&workspace, cx),
    )
}

/// It opens at the line the message left in its room (D1033).
#[gpui::test]
fn opening_it_selects_where_the_message_stood(cx: &mut TestAppContext) {
    assert_eq!(opened_where(cx, "own"), (Some(7), None));
}

/// Where the timeline leaves such lines out, it opens at the message after
/// that place.
#[gpui::test]
fn opening_it_without_its_line_selects_the_message_after(cx: &mut TestAppContext) {
    assert_eq!(opened_where(cx, "none"), (Some(8), None));
}

/// Marking its room read, or everything on its tab, reads it with no receipt
/// and no question, also where a message waits in the same room. Marking the
/// messages read leaves it.
#[gpui::test]
fn marking_read_sends_nothing_for_it(cx: &mut TestAppContext) {
    let (workspace, hand, cx) = window(cx);
    deleted(&workspace, cx, vec![gone(2, 21, 1_021, None)]);
    act(cx, SelectLast);
    act(cx, MarkReadAction::default());
    let told = asked(&hand);
    assert_eq!((told.seen, told.marked), (vec![21], vec![]));
    assert_eq!(inbox(&workspace, cx).waiting, 0);

    let both = vec![gone(2, 22, 1_022, None), gone(1, 11, 1_011, None)];
    deleted(&workspace, cx, both.clone());
    act(cx, MarkAllRead);
    assert_eq!(inbox(&workspace, cx).asking, None);
    let told = asked(&hand);
    assert_eq!((told.seen, told.marked), (vec![22, 11], vec![]));

    let more = vec![gone(2, 24, 1_024, None), gone(1, 13, 1_013, None)];
    deleted(&workspace, cx, more);
    let rooms = vec![room(1, "general", 1, 0), room(2, "garden", 0, 0)];
    list(&workspace, cx, 0, rooms);
    arrive(&workspace, cx, 0, message(1, 30, "hello"));
    let tab = TabArg::Messages;
    act(cx, SetTab { tab });
    act(cx, MarkAllRead);
    assert_eq!(inbox(&workspace, cx).asking, Some(1));
    act(cx, ConfirmMarkAll);
    let told = asked(&hand);
    assert_eq!((told.seen, told.marked), (vec![], vec![RoomKey(1)]));
    let tab = TabArg::Removals;
    act(cx, SetTab { tab });
    act(cx, MarkAllRead);
    let told = asked(&hand);
    assert_eq!((told.seen.len(), told.marked), (2, vec![]));
}

/// A muted room shows it and nothing else; a paused account is told what was
/// seen once it speaks again.
#[gpui::test]
fn a_mute_does_not_hide_it_and_a_pause_forgets_nothing(cx: &mut TestAppContext) {
    let (workspace, hand, cx) = window(cx);
    let level = RoomLevel {
        level: Level::Mute,
        from: LevelFrom::Room,
    };
    let levels = vec![(RoomKey(2), level)];
    tell(&workspace, cx, 0, AccountEvent::Levels(levels));
    arrive(&workspace, cx, 0, message(2, 30, "hello"));
    let list = vec![gone(2, 21, 1_021, None)];
    deleted(&workspace, cx, list.clone());
    let kinds: Vec<_> = inbox(&workspace, cx)
        .rows
        .iter()
        .map(|row| row.kind)
        .collect();
    assert_eq!(kinds, ["room", "deleted"]);
    let pause = |on| {
        hand.lock().unwrap_or_else(PoisonError::into_inner).paused = on;
    };
    pause(true);
    act(cx, SelectLast);
    act(cx, MarkReadAction::default());
    assert_eq!(said(&workspace, cx), Vec::<String>::new());
    pause(false);
    deleted(&workspace, cx, list);
    assert_eq!(said(&workspace, cx), Vec::<String>::new());
    assert_eq!(asked(&hand).seen, [21]);
}
