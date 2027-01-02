// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the inbox's tab of requests to join (`inbox_requests.rs`,
//! D437, D742): whom it lists and counts, that an answer goes out through
//! the account that may give it, by key and by mouse, and what a row opens.

use kyubi_core::moderation::{Act, ActQuestion, Needs, Own, Power as Strength};
use kyubi_core::room_list::Membership as Joining;
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::members::{self, Member, MembersEvent, Membership as Listed, Rest};
use kyubi_matrix::account::moderation::{Answer, Batch, ModerationCommand, Rights};
use kyubi_matrix::account::requests::{Request, RoomRequests};
use kyubi_matrix::account::rows::{Person, UserKey};
use tokio::sync::mpsc;

use super::super::super::context_menu_tests::entries;
use super::tabs::{click, numbers};
use super::*;
use crate::notify::actions::{BanAsker, MarkRead as MarkRoomRead, Select, SetTab, TabArg};

type Tell = mpsc::UnboundedSender<(usize, Answer)>;
type Sent = Arc<Mutex<Vec<(Batch, mpsc::UnboundedSender<(usize, Answer)>)>>>;

/// An actor that keeps the acts on people it is asked for.
struct Acting {
    acct: AcctId,
    sent: Sent,
}

impl AccountHandle for Acting {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::Moderation(
            ModerationCommand::Plan { batch, answers, .. }
            | ModerationCommand::Act { batch, answers, .. },
        ) = command
        {
            let mut sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
            sent.push((batch, answers));
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A window whose accounts keep what they are asked, with the tab of
/// requests open.
fn window(
    cx: &mut TestAppContext,
    accounts: usize,
) -> (Entity<Workspace>, &mut VisualTestContext, Vec<Sent>) {
    let sent: Vec<Sent> = (0..accounts).map(|_| Sent::default()).collect();
    let handles = sent.iter().map(|sent| {
        Arc::new(Acting {
            acct: AcctId::new_random(),
            sent: Arc::clone(sent),
        }) as Arc<dyn AccountHandle>
    });
    let (workspace, cx) = workspace_of(cx, handles.collect());
    for account in 0..accounts {
        let rooms = vec![room(1, "garden", 0, 0), room(2, "attic", 0, 0)];
        list(&workspace, cx, account, rooms);
    }
    let tab = TabArg::Requests;
    act(cx, SetTab { tab });
    (workspace, cx, sent)
}

/// Who asks to join room `key`, which is the profile's room `100 + key`.
/// `power` says whether the account may do more than let people in.
fn asking(key: u64, users: &[u64], power: bool) -> AccountEvent {
    let people = users.iter().map(|user| Request {
        person: Person {
            user: UserKey(*user),
            name: format!("Guest {user}"),
            id: Some(format!("@guest{user}:example.org")),
            face: Face::default(),
        },
        shared: user + 100,
        reason: Some("We met\nat the fair".to_owned()),
        cut: false,
        at: 1,
        told: true,
        lets_in: true,
        turns_down: power,
        bans: power,
    });
    AccountEvent::Requests(RoomRequests {
        room: RoomKey(key),
        shared: key + 100,
        people: people.collect(),
        told: users.iter().map(|user| user + 100).collect(),
        total: users.len(),
        start: true,
        notices: None,
    })
}

/// The one thing an account was asked since the last look, by what it is
/// and whom it is about.
fn taken(sent: &Sent) -> (Act, Vec<(u64, u64)>, Tell) {
    let mut sent = sent.lock().unwrap_or_else(PoisonError::into_inner);
    assert_eq!(sent.len(), 1, "one ask");
    let (batch, answers) = sent.pop().expect("one ask");
    let pairs = batch.pairs.iter().map(|p| (p.room.0, p.user.0)).collect();
    (batch.act, pairs, answers)
}

fn nothing_sent(sent: &Sent) -> bool {
    let sent = sent.lock().unwrap_or_else(PoisonError::into_inner);
    sent.is_empty()
}

/// Answers the one ask with a question, as the core asks before a removal
/// or a ban.
fn question(cx: &mut VisualTestContext, sent: &Sent) -> (Act, Vec<(u64, u64)>) {
    let (act, pairs, answers) = taken(sent);
    let [(room, user)] = pairs.as_slice() else {
        panic!("one person: {pairs:?}");
    };
    let asks = Answer::Asks(ActQuestion {
        room: *room,
        user: *user,
        act,
        membership: Some(Joining::Knocked),
        lasting: None,
    });
    answers.send((0, asks)).expect("the window waits");
    drop(answers);
    cx.run_until_parked();
    (act, pairs)
}

fn done(cx: &mut VisualTestContext, answers: mpsc::UnboundedSender<(usize, Answer)>) {
    answers.send((0, Answer::Done)).expect("the window waits");
    drop(answers);
    cx.run_until_parked();
}

/// Waits until a press that lets somebody in counts again (IB-34).
fn settled(cx: &mut VisualTestContext) {
    cx.executor()
        .advance_clock(Duration::from_millis(kyubi_core::inbox::SETTLE_MS));
    cx.run_until_parked();
}

/// Everybody who asks is listed under the account that may answer, and
/// counted, also where the account is muted. A room that two accounts are in
/// stands once, under the one that may do more there.
#[gpui::test]
fn everybody_who_asks_is_listed_once(cx: &mut TestAppContext) {
    let (workspace, cx, _) = window(cx, 2);
    assert_eq!(rows(&workspace, cx), Vec::<String>::new());
    tell(&workspace, cx, 0, asking(1, &[7, 8], false));
    assert_eq!(
        rows(&workspace, cx),
        ["1 request Guest 7", "1 request Guest 8"]
    );
    tell(&workspace, cx, 1, asking(1, &[7, 8], true));
    tell(&workspace, cx, 0, asking(2, &[9], true));
    let listed = [
        "1 request Guest 9",
        "2 request Guest 7",
        "2 request Guest 8",
    ];
    assert_eq!(rows(&workspace, cx), listed);
    let snap = inbox(&workspace, cx);
    assert_eq!((snap.tab, snap.requests, snap.waiting), ("requests", 3, 3));
    assert_eq!(
        snap.rows[0].text.as_deref(),
        Some("We met at the fair"),
        "the reason, on one line"
    );

    tell(&workspace, cx, 0, AccountEvent::AccountMuted(true));
    assert_eq!(inbox(&workspace, cx).requests, 3, "a mute hides nobody");

    // The other tabs count them, and list none.
    act(cx, crate::notify::actions::NextTab);
    let snap = inbox(&workspace, cx);
    assert_eq!((snap.tab, snap.requests), ("notifications", 3));
    assert!(snap.rows.is_empty());
    act(cx, crate::notify::actions::PrevTab);
    tell(&workspace, cx, 0, asking(2, &[], true));
    assert_eq!(rows(&workspace, cx).len(), 2);
}

/// The number of people an account has read says nothing of what it may do:
/// one that may turn people down answers for a room before one that may only
/// let them in, however few it has on its list. The selection stays on its
/// person when another account takes over.
#[gpui::test]
fn the_account_that_may_do_more_answers(cx: &mut TestAppContext) {
    let (workspace, cx, sent) = window(cx, 2);
    tell(&workspace, cx, 0, asking(1, &[7, 8, 9, 10], false));
    cx.simulate_keystrokes("j");
    cx.run_until_parked();
    assert_eq!(inbox(&workspace, cx).selected, Some(1));
    tell(&workspace, cx, 1, asking(1, &[8], true));
    let snap = inbox(&workspace, cx);
    assert_eq!(rows(&workspace, cx), ["2 request Guest 8"]);
    assert_eq!(snap.selected, Some(0));
    tell(&workspace, cx, 1, asking(1, &[10, 9, 8, 7], true));
    assert_eq!(inbox(&workspace, cx).selected, Some(2), "still on Guest 8");
    settled(cx);
    cx.simulate_keystrokes("a");
    cx.run_until_parked();
    assert_eq!(taken(&sent[1]).1, [(1, 8)]);
    assert!(nothing_sent(&sent[0]));
}

/// Neither the accessibility tree nor the snapshot names anybody by their
/// user ID.
#[gpui::test]
fn a_request_names_nobody_by_id(cx: &mut TestAppContext) {
    let (workspace, cx, _) = window(cx, 1);
    tell(&workspace, cx, 0, asking(1, &[7], true));
    let tree = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a tree");
    let said = tree.clone();
    assert!(said.contains("Guest 7"), "{said}");
    assert!(said.contains("asks to join garden"), "{said}");
    assert!(said.contains("reason: We met at the fair"), "{said}");
    assert!(!said.contains("@guest"), "{said}");
    let snap = format!("{:?}", inbox(&workspace, cx));
    assert!(!snap.contains("@guest"), "{snap}");
}

/// `a` lets the selected person in without a question, through their row's
/// account, and the row goes once that is done, before the list is read
/// again. A request that failed stays.
#[gpui::test]
fn the_keys_let_in(cx: &mut TestAppContext) {
    let (workspace, cx, sent) = window(cx, 2);
    tell(&workspace, cx, 1, asking(1, &[7, 8], true));
    cx.simulate_keystrokes("j a");
    cx.run_until_parked();
    let (act, pairs, answers) = taken(&sent[1]);
    assert_eq!((act, pairs.as_slice()), (Act::Invite, &[(1, 8)][..]));
    done(cx, answers);
    assert_eq!(rows(&workspace, cx), ["2 request Guest 7"]);
    assert_eq!(inbox(&workspace, cx).requests, 1);

    settled(cx);
    cx.simulate_keystrokes("secondary-enter");
    cx.run_until_parked();
    let (_, _, answers) = taken(&sent[1]);
    let failed = kyubi_matrix::account::moderation::Failure::Unclear;
    answers
        .send((0, Answer::Failed(failed)))
        .expect("the window waits");
    drop(answers);
    cx.run_until_parked();
    assert_eq!(rows(&workspace, cx), ["2 request Guest 7"]);
    assert!(nothing_sent(&sent[0]), "no other account is asked");
}

/// `d` and `shift-b` ask first, in the inbox, and `enter` alone answers
/// nothing.
#[gpui::test]
fn turning_down_and_banning_ask_first(cx: &mut TestAppContext) {
    let (workspace, cx, sent) = window(cx, 1);
    tell(&workspace, cx, 0, asking(1, &[7, 8], true));
    for (key, wanted, user) in [("d", Act::Remove, 7), ("shift-b", Act::Ban, 8)] {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        let (act, pairs) = question(cx, &sent[0]);
        assert_eq!((act, pairs.as_slice()), (wanted, &[(1, user)][..]));
        let panel = cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let inbox = ws.layout.find(ViewKind::Notifications.key());
            let asked = ws.acting_snap(cx).expect("the question");
            assert_eq!(Some(asked.panel), inbox.map(|panel| panel.raw()));
            ws.layout.focused_panel().raw()
        });
        assert_eq!(numbers(&workspace, cx, (0, 1)).0, panel);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(nothing_sent(&sent[0]), "enter alone sends nothing");
        cx.simulate_keystrokes("y");
        cx.run_until_parked();
        let (act, _, answers) = taken(&sent[0]);
        assert_eq!(act, wanted);
        done(cx, answers);
    }
    assert_eq!(rows(&workspace, cx), Vec::<String>::new());
    assert_eq!(inbox(&workspace, cx).waiting, 0);
}

/// The question begins in the field for the reason, so that no letter of a
/// reason typed at once answers it, or answers whoever is next in the list
/// (B1412). `secondary-enter` sends the reason, and `escape` leaves the field
/// first and then the question.
#[gpui::test]
fn a_reason_typed_at_once_answers_nobody(cx: &mut TestAppContext) {
    let (workspace, cx, sent) = window(cx, 1);
    tell(&workspace, cx, 0, asking(1, &[7, 8], true));
    let (start, rest) = ("No, sorry", ", you may ask again");
    let reason = format!("{start}{rest}");
    for (key, wanted) in [("d", Act::Remove), ("shift-b", Act::Ban)] {
        // Also before the account has said a word about it.
        cx.simulate_keystrokes(key);
        cx.simulate_input(start);
        cx.run_until_parked();
        assert_eq!(question(cx, &sent[0]).0, wanted);
        cx.simulate_input(rest);
        cx.run_until_parked();
        assert!(nothing_sent(&sent[0]), "it is text");
        let typed = cx.update(|_, cx| workspace.read(cx).acting_snap(cx));
        let typed = typed.expect("the question waits");
        assert_eq!(typed.reason_chars, reason.chars().count());
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.update(|_, cx| workspace.read(cx).acting_snap(cx).is_some()));
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.update(|_, cx| workspace.read(cx).acting_snap(cx).is_none()));
        assert!(nothing_sent(&sent[0]));
    }
    cx.simulate_keystrokes("d");
    cx.run_until_parked();
    question(cx, &sent[0]);
    cx.simulate_input(&reason);
    cx.simulate_keystrokes("secondary-enter");
    cx.run_until_parked();
    let with = sent[0].lock().unwrap_or_else(PoisonError::into_inner);
    let given = with[0].0.reason.as_ref().map(|r| r.text().to_owned());
    assert_eq!(given.as_deref(), Some(reason.as_str()));
}

/// The buttons of a row answer for that row, whichever is selected, and open
/// nothing. An answer the account may not give has no button.
#[gpui::test]
fn the_buttons_answer_their_own_row(cx: &mut TestAppContext) {
    let (workspace, cx, sent) = window(cx, 1);
    tell(&workspace, cx, 0, asking(1, &[7, 8], true));
    tell(&workspace, cx, 0, asking(2, &[9], false));
    let (panel, key) = numbers(&workspace, cx, (0, 1));
    let button = |key: u64, user: u64, name: &str| {
        format!("kyubi.panel.notifications.{panel}.room.{key}.asks.{user}.{name}")
    };
    click(cx, button(key, 8, "turn_down"));
    assert_eq!(question(cx, &sent[0]), (Act::Remove, vec![(1, 8)]));
    cx.simulate_keystrokes("escape escape");
    cx.run_until_parked();
    click(cx, button(key, 8, "let_in"));
    let (act, pairs, answers) = taken(&sent[0]);
    assert_eq!((act, pairs), (Act::Invite, vec![(1, 8)]));
    done(cx, answers);
    assert_eq!(shown(&workspace, cx), None, "the row was not opened");
    assert_eq!(rows(&workspace, cx).len(), 2);

    let (_, other) = numbers(&workspace, cx, (0, 2));
    let missing: &'static str = Box::leak(button(other, 9, "turn_down").into_boxed_str());
    assert!(cx.debug_bounds(missing).is_none());
    settled(cx);
    click(cx, button(other, 9, "let_in"));
    assert_eq!(taken(&sent[0]).1, [(2, 9)]);
}

/// The menu of a row bans, which has no button, and is about the row it was
/// opened on.
#[gpui::test]
fn the_menu_bans(cx: &mut TestAppContext) {
    let (workspace, cx, sent) = window(cx, 1);
    tell(&workspace, cx, 0, asking(1, &[7, 8], true));
    let (panel, key) = numbers(&workspace, cx, (0, 1));
    let words: &'static str =
        Box::leak(format!("inbox-{panel}-asks-{key}-8-words").into_boxed_str());
    let place = cx.debug_bounds(words).expect("it is drawn").center();
    cx.simulate_mouse_down(place, gpui::MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(place, gpui::MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
    let entries = entries(&workspace, cx);
    assert_eq!(entries[..3], ["let_in", "turn_down", "ban"]);
    cx.simulate_keystrokes("down down enter");
    cx.run_until_parked();
    assert_eq!(question(cx, &sent[0]), (Act::Ban, vec![(1, 8)]));
}

/// A click opens the room's members at those who ask, with the person
/// selected once the list names them.
#[gpui::test]
fn a_row_opens_the_list_at_its_person(cx: &mut TestAppContext) {
    let (workspace, cx, sent) = window(cx, 1);
    tell(&workspace, cx, 0, asking(1, &[7, 8], true));
    let (panel, key) = numbers(&workspace, cx, (0, 1));
    click(cx, format!("inbox-{panel}-asks-{key}-8-words"));
    let member = |user: u64| Member {
        user: UserKey(user),
        display_name: Some(format!("Guest {user}")),
        user_id: format!("@guest{user}:example.org"),
        own: false,
        membership: Listed::Asking,
        power: members::Power::Level(0),
        listed: false,
        role: members::Role::User,
        reason: None,
        face: Face::default(),
    };
    let own = Own {
        joined: true,
        power: Strength::Level(100),
    };
    let needs = Needs {
        invite: 0,
        kick: 50,
        ban: 50,
        power_levels: 100,
    };
    let answered = MembersEvent::List {
        room: RoomKey(1),
        outcome: Ok(vec![member(7), member(8)]),
        rest: Rest::Nothing,
        rights: Some(Rights {
            own,
            needs,
            users_default: 0,
            deletes: true,
        }),
    };
    tell(&workspace, cx, 0, AccountEvent::Members(answered));
    let (membership, chosen) = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel();
        let chosen = ws.selected_member(panel.raw()).map(|m| m.user);
        (ws.shown_membership(panel), chosen)
    });
    assert_eq!(membership, Some(Listed::Asking));
    assert_eq!(chosen, Some(UserKey(8)));
    assert!(nothing_sent(&sent[0]));
}

/// Where a room has more who ask than are listed, a last row says how many
/// and opens the whole list.
#[gpui::test]
fn those_that_are_not_listed_are_said(cx: &mut TestAppContext) {
    let (workspace, cx, _) = window(cx, 1);
    let AccountEvent::Requests(mut many) = asking(1, &[7], true) else {
        panic!("requests");
    };
    many.total = 600;
    tell(&workspace, cx, 0, AccountEvent::Requests(many));
    let snap = inbox(&workspace, cx);
    assert_eq!((snap.requests, snap.rows.len()), (600, 2));
    let last = &snap.rows[1];
    assert_eq!(
        (last.kind, last.text.as_deref()),
        ("more", Some("Show 599 more who ask to join"))
    );
    cx.simulate_keystrokes("shift-g enter");
    cx.run_until_parked();
    let membership = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.shown_membership(ws.layout.focused_panel())
    });
    assert_eq!(membership, Some(Listed::Asking));
}

/// Nobody is answered in place of a request that has left the list, and the
/// acts say so where the row is of nobody.
#[gpui::test]
fn an_answer_needs_the_request_that_was_drawn(cx: &mut TestAppContext) {
    let (workspace, cx, sent) = window(cx, 1);
    tell(&workspace, cx, 0, asking(1, &[7, 8], true));
    workspace.update_in(cx, |ws, window, cx| {
        // The first took their request back before the next frame.
        ws.account_event(0, asking(1, &[8], true), cx);
        ws.answer_in_inbox(Act::Invite, window, cx);
    });
    cx.run_until_parked();
    assert!(nothing_sent(&sent[0]));
    let left = "Refused: the inbox no longer lists that";
    assert_eq!(status(&workspace, cx).as_deref(), Some(left));

    act(cx, MarkRoomRead::default());
    let refused = "Refused: a request to join has nothing to read";
    assert_eq!(status(&workspace, cx).as_deref(), Some(refused));
    let (_, key) = numbers(&workspace, cx, (0, 1));
    act(
        cx,
        Select {
            room: Some(key),
            user: Some(7),
            ..Select::default()
        },
    );
    act(cx, BanAsker);
    assert!(nothing_sent(&sent[0]), "a row that is gone is not chosen");
}

/// `u` shows the profile of who asks.
#[gpui::test]
fn the_profile_of_who_asks_opens(cx: &mut TestAppContext) {
    let (workspace, cx, _) = window(cx, 1);
    tell(&workspace, cx, 0, asking(1, &[7, 8], true));
    cx.simulate_keystrokes("j u");
    cx.run_until_parked();
    let kind = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    });
    let PanelKind::Person(0, person) = kind else {
        panic!("no profile: {kind:?}");
    };
    assert_eq!((person.room, person.user), (RoomKey(1), UserKey(8)));
}

/// The key that agreed to turn somebody down, pressed once more, a key that
/// is held and the second half of a double click let in nobody: the list has
/// moved under them. Choosing somebody or waiting makes the next press count
/// (IB-34).
#[gpui::test]
fn a_second_press_lets_in_nobody(cx: &mut TestAppContext) {
    let (workspace, cx, sent) = window(cx, 1);
    tell(&workspace, cx, 0, asking(1, &[7, 8, 9, 10, 11], true));
    cx.simulate_keystrokes("d");
    cx.run_until_parked();
    question(cx, &sent[0]);
    cx.simulate_keystrokes("secondary-enter");
    cx.run_until_parked();
    let (act, pairs, answers) = taken(&sent[0]);
    assert_eq!((act, pairs.as_slice()), (Act::Remove, &[(1, 7)][..]));
    done(cx, answers);
    for _ in 0..30 {
        cx.simulate_keystrokes("secondary-enter");
        cx.executor().advance_clock(Duration::from_millis(40));
        cx.run_until_parked();
        assert!(nothing_sent(&sent[0]));
    }
    settled(cx);
    cx.simulate_keystrokes("a");
    cx.run_until_parked();
    let (_, pairs, answers) = taken(&sent[0]);
    assert_eq!(pairs, [(1, 8)]);
    done(cx, answers);

    // The row that moved up under the pointer.
    let (panel, key) = numbers(&workspace, cx, (0, 1));
    let button =
        |user: u64| format!("kyubi.panel.notifications.{panel}.room.{key}.asks.{user}.let_in");
    click(cx, button(9));
    assert!(nothing_sent(&sent[0]));
    // A choice is a choice.
    cx.simulate_keystrokes("j a");
    cx.run_until_parked();
    let (_, pairs, answers) = taken(&sent[0]);
    assert_eq!(pairs, [(1, 10)]);
    done(cx, answers);
    settled(cx);
    click(cx, button(9));
    assert_eq!(taken(&sent[0]).1, [(1, 9)]);
}

/// A stranger who asks at the moment of a click stands where another was: the
/// click lets in nobody. One who comes below moves nobody (IB-34).
#[gpui::test]
fn a_row_that_moved_takes_no_click(cx: &mut TestAppContext) {
    let (workspace, cx, sent) = window(cx, 1);
    tell(&workspace, cx, 0, asking(1, &[7], true));
    let (panel, key) = numbers(&workspace, cx, (0, 1));
    let button =
        |user: u64| format!("kyubi.panel.notifications.{panel}.room.{key}.asks.{user}.let_in");
    tell(&workspace, cx, 0, asking(1, &[8, 7], true));
    click(cx, button(8));
    assert!(nothing_sent(&sent[0]));
    settled(cx);
    tell(&workspace, cx, 0, asking(1, &[8, 7, 9], true));
    click(cx, button(8));
    assert_eq!(taken(&sent[0]).1, [(1, 8)]);
}

/// Somebody who does not ask any more is not let in (MO-24) and leaves the
/// list. A list made before an answer does not bring back whom it answered,
/// and one with a later request of theirs does.
#[gpui::test]
fn whoever_was_answered_or_withdrew_is_gone(cx: &mut TestAppContext) {
    let (workspace, cx, sent) = window(cx, 1);
    tell(&workspace, cx, 0, asking(1, &[7, 8], true));
    cx.simulate_keystrokes("a");
    cx.run_until_parked();
    let batch = sent[0].lock().unwrap_or_else(PoisonError::into_inner)[0]
        .0
        .answers;
    assert!(batch, "the account is told that it answers a request");
    let (_, _, answers) = taken(&sent[0]);
    let gone = Answer::Refused(kyubi_core::moderation::Refusal::NotAsking);
    answers.send((0, gone)).expect("the window waits");
    drop(answers);
    cx.run_until_parked();
    assert_eq!(rows(&workspace, cx), ["1 request Guest 8"]);
    let said = cx.update(|_, cx| format!("{:?}", workspace.read(cx).status));
    assert!(said.contains("does not ask to join any more"), "{said}");

    settled(cx);
    cx.simulate_keystrokes("a");
    cx.run_until_parked();
    let (_, _, answers) = taken(&sent[0]);
    done(cx, answers);
    assert_eq!(rows(&workspace, cx), Vec::<String>::new());
    tell(&workspace, cx, 0, asking(1, &[8, 9], true));
    assert_eq!(rows(&workspace, cx), ["1 request Guest 9"]);
    assert_eq!(inbox(&workspace, cx).requests, 1);
    let AccountEvent::Requests(mut later) = asking(1, &[8, 9], true) else {
        unreachable!("a list of requests");
    };
    later.people[0].at = 2;
    tell(&workspace, cx, 0, AccountEvent::Requests(later));
    assert_eq!(rows(&workspace, cx).len(), 2);
}

/// An account that is stopped answers for no room that another is in.
#[gpui::test]
fn a_stopped_account_leaves_the_answer_to_another(cx: &mut TestAppContext) {
    let (workspace, cx, _) = window(cx, 2);
    tell(&workspace, cx, 0, asking(1, &[7], true));
    tell(&workspace, cx, 1, asking(1, &[7], false));
    assert_eq!(rows(&workspace, cx), ["1 request Guest 7"]);
    workspace.update(cx, |ws, cx| ws.stayed_stopped(0, cx));
    cx.run_until_parked();
    assert_eq!(rows(&workspace, cx), ["2 request Guest 7"]);
}
