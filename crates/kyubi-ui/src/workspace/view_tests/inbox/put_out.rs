// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of being removed from a room or banned from it (D438): the
//! inbox lists it on the Removals tab as a mention, with who and why (D1247);
//! the room's panel says it
//! in place of the message field and lets the account join again; and what
//! was seen is told to the account alone, never to the homeserver.

use kyubi_core::inbox::removal::{How, Removal};
use kyubi_core::knocking::WayIn;
use kyubi_matrix::account::knocking::{KnockCommand, LookOutcome, Looked, Place};
use kyubi_matrix::account::membership::{MembershipChange, MembershipError, MembershipOutcome};
use kyubi_matrix::account::person::CutText;
use kyubi_matrix::account::put_out::OutOf;
use kyubi_matrix::account::receipts::ReceiptCommand;
use kyubi_matrix::account::rows::Person;

use super::super::click;
use super::*;
use crate::notify::actions::{MarkRead as MarkRoomRead, SetTab, TabArg, WriteSelected};
use crate::workspace::PutOutSnap;
use crate::workspace::knocking_actions::question::Cancel as CancelKnock;
use crate::workspace::membership_actions::JoinAgain;
use crate::workspace::people::UNNAMED_PERSON;
use crate::workspace::people::tests::person;

mod other_bans;

/// What the account was asked for: the rooms seen, the ways back, and how
/// many receipts, and the timelines opened.
#[derive(Default)]
struct Asked {
    seen: Vec<RoomKey>,
    rejoins: Vec<(RoomKey, oneshot::Sender<MembershipOutcome>)>,
    /// The rooms it was asked about, whether they can be asked to join.
    looks: Vec<(Place, bool, oneshot::Sender<LookOutcome>)>,
    receipts: usize,
    timelines: Vec<RoomKey>,
    /// Whether the account is paused, so that nobody hears.
    paused: bool,
}

struct Door {
    acct: AcctId,
    asked: Arc<Mutex<Asked>>,
}

impl AccountHandle for Door {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        if asked.paused {
            return Err(ActorGone);
        }
        match command {
            Command::PutOutSeen(rooms) => asked.seen.extend(rooms),
            Command::Rejoin { room, done } => asked.rejoins.push((room, done)),
            Command::OpenTimeline { room, .. } => asked.timelines.push(room),
            Command::Knock(KnockCommand::Look {
                place,
                join_refused,
                done,
            }) => asked.looks.push((place, join_refused, done)),
            Command::MarkRead(_) | Command::Receipts(ReceiptCommand::Permitted(_)) => {
                asked.receipts += 1;
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

fn warden() -> Person {
    person(77, Some("Warden"), "@warden:example.org")
}

/// Room `key`, which the account is out of.
pub(in crate::workspace::view_tests) fn out(
    key: u64,
    how: How,
    by: Option<Person>,
    reason: Option<&str>,
) -> OutOf {
    let mut room = room(key, &format!("room {key}"), 0, 0);
    room.membership = if how == How::Banned {
        Membership::Banned
    } else {
        Membership::Left
    };
    OutOf {
        removal: Removal {
            room: key,
            event: 100 + key,
            at: NOON + key,
            how,
            seen: false,
            lifted: false,
        },
        event: SharedEvent {
            room: key,
            id: 100 + key,
        },
        room,
        by,
        reason: reason.map(|text| CutText {
            text: text.to_owned(),
            cut: false,
        }),
        named: true,
        quiet: false,
    }
}

/// A window with one account and its open inbox, at the Removals tab.
fn window(
    cx: &mut TestAppContext,
) -> (Entity<Workspace>, Arc<Mutex<Asked>>, &mut VisualTestContext) {
    let asked = Arc::<Mutex<Asked>>::default();
    let handle = Arc::new(Door {
        acct: AcctId::new_random(),
        asked: Arc::clone(&asked),
    });
    let (workspace, cx) = workspace_of(cx, vec![handle]);
    let tab = TabArg::Removals;
    act(cx, SetTab { tab });
    list(&workspace, cx, 0, vec![room(1, "general", 0, 0)]);
    (workspace, asked, cx)
}

fn put_out(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, list: Vec<OutOf>) {
    tell(workspace, cx, 0, AccountEvent::PutOut(list));
}

/// What the focused room's panel says in place of the message field.
fn bar(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<PutOutSnap> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Timeline { put_out, .. }) => put_out,
            other => panic!("no timeline: {other:?}"),
        }
    })
}

fn seen(asked: &Mutex<Asked>) -> Vec<RoomKey> {
    let mut asked = asked.lock().unwrap_or_else(PoisonError::into_inner);
    std::mem::take(&mut asked.seen)
}

/// Each entry says who did what and why, and counts as a mention, whatever
/// the room lists still hold. Somebody without a name is not named by their
/// user ID in a snapshot, and where nobody is named the row says so.
#[gpui::test]
fn it_is_listed_as_a_mention_with_who_and_why(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window(cx);
    let nameless = person(78, None, "@nameless:example.org");
    put_out(
        &workspace,
        cx,
        vec![
            out(4, How::Ended, None, None),
            out(3, How::Banned, Some(nameless), None),
            out(2, How::Removed, Some(warden()), Some("Off\ntopic")),
        ],
    );
    let snap = inbox(&workspace, cx);
    assert_eq!((snap.tab, snap.waiting, snap.removals), ("removals", 3, 3));
    let said: Vec<_> = snap
        .rows
        .iter()
        .filter(|row| row.kind == "put_out")
        .map(|row| (row.name.as_str(), row.text.as_deref().unwrap_or_default()))
        .collect();
    assert_eq!(
        said,
        [
            (
                "",
                "You are no longer in this room: your homeserver does not say why"
            ),
            (
                UNNAMED_PERSON,
                "banned you from this room: no reason was given"
            ),
            (
                "Warden",
                "removed you from this room: \u{201c}Off topic\u{201d}"
            ),
        ]
    );
    let rooms: Vec<_> = snap.rows.iter().filter(|row| row.kind == "room").collect();
    assert_eq!(rooms.len(), 3);
    assert_eq!(rooms[2].name, "room 2");
    assert!(!format!("{snap:?}").contains("@nameless"));
    // None of it is among the messages, whatever the filter.
    for filter in [FilterArg::All, FilterArg::Mentions] {
        act(cx, SetFilter { filter });
        let snap = inbox(&workspace, cx);
        assert_eq!(
            (snap.tab, snap.rows.len(), snap.waiting),
            ("messages", 0, 3)
        );
    }
}

/// The homeserver refuses the one way back that was asked for, and says
/// `way` of the room.
fn not_let_in(asked: &Mutex<Asked>, cx: &mut VisualTestContext, way: WayIn) {
    let ways = {
        let mut asked = asked.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut asked.rejoins)
    };
    let [(at, done)] = <[_; 1]>::try_from(ways).expect("one request");
    assert_eq!(at, RoomKey(2));
    done.send(Err(MembershipError::NotAllowed)).expect("waits");
    cx.run_until_parked();
    let looks = {
        let mut asked = asked.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut asked.looks)
    };
    let [(place, refused, done)] = <[_; 1]>::try_from(looks).expect("one look");
    assert_eq!((place, refused), (Place::Room(RoomKey(2)), true));
    let looked = Looked {
        room: Some(RoomKey(2)),
        name: None,
        way,
    };
    done.send(Ok(looked)).expect("waits");
    cx.run_until_parked();
}

/// Opening the entry opens the room with the bar, which is then seen. The
/// panel takes the keys, writing is refused, and "Join again" asks the
/// room's own account once. Where the homeserver does not let it in, the
/// room may take requests to join: then the question for one opens.
#[gpui::test]
fn the_room_says_it_and_can_be_joined_again(cx: &mut TestAppContext) {
    let (workspace, asked, cx) = window(cx);
    let entry = out(2, How::Removed, Some(warden()), Some("Off topic"));
    put_out(&workspace, cx, vec![entry.clone()]);
    act(cx, SelectLast);
    act(cx, WriteSelected);
    assert_eq!(shown(&workspace, cx), Some((0, 2)));
    assert_eq!(seen(&asked), [], "nobody looks at the window");
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert_eq!(status(&workspace, cx), None, "nothing was refused");
    let said = bar(&workspace, cx).expect("the bar is there");
    assert_eq!((said.how, said.by, said.reason_chars), ("removed", true, 9));
    assert!(said.rejoins && !said.rejoining);
    assert_eq!(seen(&asked), [RoomKey(2)]);
    // The account's list says so in its turn, and it is told once.
    let mut read = entry;
    read.removal.seen = true;
    put_out(&workspace, cx, vec![read]);
    assert_eq!(seen(&asked), []);
    assert_eq!(rows(&workspace, cx), Vec::<String>::new());

    click(cx, "put_out.join_again");
    assert!(bar(&workspace, cx).is_some_and(|bar| bar.rejoining));
    act(cx, JoinAgain);
    not_let_in(&asked, cx, WayIn::Closed);
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(said.contains("may need an invitation"), "{said}");
    act(cx, JoinAgain);
    not_let_in(&asked, cx, WayIn::Ask);
    let question = cx.update(|_, cx| workspace.read(cx).knock_snap(cx));
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    assert_eq!(question.map(|question| question.panel), Some(panel));
    act(cx, CancelKnock);

    act(cx, JoinAgain);
    let way = {
        let mut asked = asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.rejoins.pop()
    };
    let joined = MembershipChange::Joined { space: false };
    way.expect("asked again").1.send(Ok(joined)).expect("waits");
    let rooms = vec![room(1, "general", 0, 0), room(2, "room 2", 0, 0)];
    list(&workspace, cx, 0, rooms);
    assert!(bar(&workspace, cx).is_none(), "the message field is back");
}

/// A ban offers no way back until it is lifted, and a removal while the
/// room is open shows in it at once.
#[gpui::test]
fn a_ban_offers_no_way_back(cx: &mut TestAppContext) {
    let (workspace, asked, cx) = window(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    assert!(bar(&workspace, cx).is_none());
    let mut entry = out(1, How::Banned, Some(warden()), None);
    list(&workspace, cx, 0, Vec::new());
    put_out(&workspace, cx, vec![entry.clone()]);
    let said = bar(&workspace, cx).expect("the bar is there");
    assert!(said.how == "banned" && !said.rejoins);
    act(cx, JoinAgain);
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(said.starts_with("Refused"), "{said}");
    assert!(
        asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .rejoins
            .is_empty()
    );
    entry.removal.lifted = true;
    put_out(&workspace, cx, vec![entry]);
    let said = bar(&workspace, cx).expect("the bar is still there");
    assert!(said.lifted && said.rejoins);
}

/// Marking the room read, or all of them, tells the account that it was
/// seen. It asks nothing first, and asks for no receipt in a room it is out of.
#[gpui::test]
fn marking_it_read_sends_nothing(cx: &mut TestAppContext) {
    let (workspace, asked, cx) = window(cx);
    put_out(
        &workspace,
        cx,
        vec![
            out(3, How::Banned, Some(warden()), None),
            out(2, How::Removed, Some(warden()), None),
        ],
    );
    act(cx, SelectLast);
    act(cx, MarkRoomRead::default());
    assert_eq!(seen(&asked), [RoomKey(2)]);
    act(cx, MarkAllRead);
    assert_eq!(inbox(&workspace, cx).asking, None);
    assert_eq!(seen(&asked), [RoomKey(3)], "each is told once");
    let receipts = asked
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .receipts;
    assert_eq!(receipts, 0);
}

/// What was seen while the account was paused stays seen, and the account is
/// told once it runs again.
#[gpui::test]
fn a_paused_account_is_told_later(cx: &mut TestAppContext) {
    let (workspace, asked, cx) = window(cx);
    let entry = out(2, How::Removed, Some(warden()), None);
    put_out(&workspace, cx, vec![entry.clone()]);
    let pause = |paused| {
        let mut asked = asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.paused = paused;
    };
    pause(true);
    act(cx, MarkAllRead);
    assert_eq!(inbox(&workspace, cx).waiting, 0);
    pause(false);
    put_out(&workspace, cx, vec![entry.clone()]);
    assert_eq!(seen(&asked), [RoomKey(2)]);
    assert_eq!(inbox(&workspace, cx).waiting, 0);
    let mut read = entry;
    read.removal.seen = true;
    put_out(&workspace, cx, vec![read]);
    assert_eq!(seen(&asked), []);
}

/// What waited in a room goes with it: only the entry itself is unread.
#[gpui::test]
fn what_waited_in_the_room_is_read_with_it(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window(cx);
    list(&workspace, cx, 0, vec![room(2, "room 2", 1, 0)]);
    let mut waiting = message(2, 1, "hello");
    waiting.at = NOON;
    arrive(&workspace, cx, 0, waiting);
    let snap = inbox(&workspace, cx);
    assert_eq!((snap.waiting, snap.removals), (1, 0));
    list(&workspace, cx, 0, Vec::new());
    let entry = out(2, How::Removed, Some(warden()), None);
    put_out(&workspace, cx, vec![entry]);
    let snap = inbox(&workspace, cx);
    let kinds: Vec<_> = snap.rows.iter().map(|row| row.kind).collect();
    assert_eq!(kinds, ["room", "put_out"]);
    assert_eq!((snap.waiting, snap.removals), (1, 1));
}

/// The notification says at `full` what happened, after the name of who did
/// it, and opens the room at its bar.
#[gpui::test]
fn the_notification_says_what_happened(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window(cx);
    let entry = out(2, How::Removed, Some(warden()), Some("Off topic"));
    let mut facts = message(2, 102, "");
    facts.event = entry.event;
    facts.sender_name = "Warden".to_owned();
    facts.settings.enabled = true;
    facts.settings.content = ContentLevel::Full;
    put_out(&workspace, cx, vec![entry]);
    tell(
        &workspace,
        cx,
        0,
        AccountEvent::PutOutNotifies(Box::new(facts)),
    );
    let said = cx.update(|_, cx| workspace.read(cx).notifier.latest_text());
    let (_, body) = said.expect("it notified");
    assert_eq!(
        body,
        "Warden: removed you from this room: \u{201c}Off topic\u{201d}"
    );
    act(cx, OpenNotification { id: None });
    assert_eq!(shown(&workspace, cx), Some((0, 2)));
    assert!(bar(&workspace, cx).is_some());
}
