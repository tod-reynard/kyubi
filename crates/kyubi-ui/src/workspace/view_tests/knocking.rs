// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of asking to join a room, of what becomes of it, and of the
//! requests of others (`knocking.rs`, `requests.rs`; D740 to D742), with a
//! fake account that keeps what it is asked: nothing is sent before the
//! question is agreed to, `enter` alone never sends, the reason goes out as
//! it stands, a request that failed keeps it, an answer that comes late
//! takes no keys, and a notification comes once until the user has looked.

use std::sync::{Arc, Mutex, PoisonError};

use eyeball_im::VectorDiff;
use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::knocking::{Outcome, WayIn};
use kyubi_core::layout::OpenKind;
use kyubi_core::levels::{Level, LevelFrom, RoomLevel};
use kyubi_core::moderation::{Act, ActQuestion, Needs, Own, Power};
use kyubi_core::notify::{ContentLevel, NotifySettings};
use kyubi_core::quiet::QuietHours;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command, Tab};
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::knocking::{
    KnockCommand, KnockError, KnockOutcome, LookOutcome, Looked, Place,
};
use kyubi_matrix::account::links::{LinkCommand, LinkError, LinkOutcome};
use kyubi_matrix::account::members::{self, Member, MembersEvent};
use kyubi_matrix::account::membership::{MembershipAsk, MembershipChange};
use kyubi_matrix::account::moderation::{Answer, Batch, ModerationCommand, Rights};
use kyubi_matrix::account::requests::{Answered, Notices, Request, RoomRequests};
use kyubi_matrix::account::rows::{Membership, Person, RoomEntry, RoomKey, UserKey};
use kyubi_matrix::storage::AcctId;
use tokio::sync::{mpsc, oneshot};

use super::{click, workspace};
use crate::accounts::composer;
use crate::workspace::link_opener::Agreed;
use crate::workspace::{KnockSnap, RequestsSnap, Workspace, knocking_actions as knocking};

const HOME: RoomKey = RoomKey(1);
const DOOR: RoomKey = RoomKey(2);

/// What the account was asked and has not answered.
#[derive(Default)]
struct Asked {
    looks: Vec<(Place, bool, oneshot::Sender<LookOutcome>)>,
    knocks: Vec<(Place, String, bool, oneshot::Sender<KnockOutcome>)>,
    links: Vec<(String, oneshot::Sender<LinkOutcome>)>,
    withdrawn: usize,
    batches: Vec<Batch>,
    /// Who is told what came of the batches.
    answers: Vec<mpsc::UnboundedSender<(usize, Answer)>>,
    /// The room each request was agreed to for.
    named: Vec<Option<RoomKey>>,
}

struct Keeping {
    acct: AcctId,
    asked: Arc<Mutex<Asked>>,
}

impl AccountHandle for Keeping {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        match command {
            Command::Knock(KnockCommand::Look {
                place,
                join_refused,
                done,
            }) => asked.looks.push((place, join_refused, done)),
            Command::Knock(KnockCommand::Ask {
                place,
                named,
                reason,
                confirmed,
                done,
            }) => {
                asked.named.push(named);
                asked.knocks.push((place, reason, confirmed, done));
            }
            Command::Links(LinkCommand::Open { href, done, .. }) => {
                asked.links.push((href, done));
            }
            Command::ChangeMembership(change) if change.ask == MembershipAsk::Withdraw => {
                asked.withdrawn += 1;
                let _answered = change.done.send(Ok(MembershipChange::Left));
            }
            Command::Moderation(
                ModerationCommand::Plan { batch, answers, .. }
                | ModerationCommand::Act { batch, answers, .. },
            ) => {
                asked.batches.push(batch);
                asked.answers.push(answers);
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

fn entry(room: RoomKey, membership: Membership) -> RoomEntry {
    RoomEntry {
        messages: 0,
        notifications: 0,
        room,
        name: format!("room {}", room.0),
        direct: false,
        highlights: 0,
        everyone: 0,
        silent: 0,
        membership,
        space: false,
        encrypted: false,
        topic: None,
        face: Face::default(),
        address: format!("#room{}:example.org", room.0),
        direct_with: Vec::new(),
        latest: None,
    }
}

struct Window<'a> {
    workspace: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    asked: Arc<Mutex<Asked>>,
}

impl<'a> Window<'a> {
    /// A window on the room `HOME`.
    fn new(cx: &'a mut TestAppContext) -> Self {
        let asked = Arc::<Mutex<Asked>>::default();
        let handle = Keeping {
            acct: AcctId::new_random(),
            asked: Arc::clone(&asked),
        };
        let (workspace, cx) = workspace(cx, Arc::new(handle));
        let mut window = Self {
            workspace,
            cx,
            asked,
        };
        window.rooms(&[(HOME, Membership::Joined)]);
        window.open(HOME);
        window
    }

    /// Replaces the account's list of rooms, as its actor does.
    fn rooms(&mut self, rooms: &[(RoomKey, Membership)]) {
        let values: eyeball_im::Vector<_> = rooms.iter().map(|(r, m)| entry(*r, *m)).collect();
        let diffs = vec![VectorDiff::Reset { values }];
        self.told(AccountEvent::Rooms(diffs.clone()));
        let tab = Tab::Outside;
        self.told(AccountEvent::TabRooms { tab, diffs });
    }

    fn told(&mut self, event: AccountEvent) {
        self.workspace
            .update(self.cx, |ws, cx| ws.account_event(0, event, cx));
        self.cx.run_until_parked();
    }

    fn open(&mut self, room: RoomKey) {
        self.workspace.update_in(self.cx, |ws, window, cx| {
            ws.open_room(0, room, OpenKind::Target, window, cx);
        });
        self.cx.run_until_parked();
    }

    fn asked<T>(&self, f: impl FnOnce(&mut Asked) -> T) -> T {
        f(&mut self.asked.lock().expect("one test"))
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    fn typed(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    /// Puts the keys in the composer and writes `line` there.
    fn command(&mut self, line: &str) {
        self.workspace.update_in(self.cx, |ws, window, cx| {
            let at = ws.messages_at(ws.layout.focused_panel());
            ws.focus_composer_at(at.expect("a composer"), window, cx);
        });
        self.cx.run_until_parked();
        self.typed(line);
        self.keys("enter");
    }

    /// The homeserver says how the account gets in, for the one look that
    /// waits; gives what was looked at.
    fn looked(&mut self, way: WayIn) -> (Place, bool) {
        let (place, refused, done) = self.asked(|asked| {
            assert_eq!(asked.looks.len(), 1, "one look");
            asked.looks.pop().expect("one look")
        });
        done.send(Ok(Looked {
            room: Some(DOOR),
            name: Some("Garden\u{202e}".to_owned()),
            way,
        }))
        .expect("the window waits");
        self.cx.run_until_parked();
        (place, refused)
    }

    /// The one request that went out, answered with `outcome`.
    fn knocked(&mut self, outcome: KnockOutcome) -> (Place, String, bool) {
        let (place, reason, confirmed, done) = self.asked(|asked| {
            assert_eq!(asked.knocks.len(), 1, "one request");
            asked.knocks.pop().expect("one request")
        });
        done.send(outcome).expect("the window waits");
        self.cx.run_until_parked();
        (place, reason, confirmed)
    }

    fn sent_nothing(&self) -> bool {
        self.asked(|asked| asked.knocks.is_empty())
    }

    fn question(&mut self) -> Option<KnockSnap> {
        let workspace = &self.workspace;
        self.cx.update(|_, cx| workspace.read(cx).knock_snap(cx))
    }

    fn requests(&mut self) -> Vec<RequestsSnap> {
        let workspace = &self.workspace;
        self.cx.update(|_, cx| workspace.read(cx).requests_snap())
    }

    /// The room of the focused panel, with the kind of its page.
    fn page(
        &mut self,
    ) -> (
        Option<RoomKey>,
        Option<(&'static str, Option<&'static str>)>,
    ) {
        let workspace = &self.workspace;
        self.cx.update(|_, cx| {
            let ws = workspace.read(cx);
            match ws.panel_kind(ws.layout.focused_panel()) {
                super::super::PanelKind::Timeline(account, room) => (
                    Some(room),
                    ws.invitation_snap(account, room)
                        .map(|page| (page.kind, page.answered)),
                ),
                _ => (None, None),
            }
        })
    }

    fn said(&mut self) -> String {
        let workspace = &self.workspace;
        self.cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let status = ws.status.as_deref().map(str::to_owned);
            status
                .or_else(|| ws.notice.as_ref().map(ToString::to_string))
                .unwrap_or_default()
        })
    }

    /// The text of the latest notification that was posted.
    fn posted(&mut self) -> Option<(String, String)> {
        let workspace = &self.workspace;
        self.cx
            .update(|_, cx| workspace.read(cx).notifier.latest_text())
    }
}

/// `/knock` asks the homeserver about the room, and then the user. `enter`
/// alone sends nothing; the reason goes out as it stands, once; and the room
/// opens with the request that waits.
#[gpui::test]
fn a_command_asks_before_it_knocks(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.command("/knock --via one.example !far:example.org We met at the fair");
    assert!(w.question().is_none(), "nothing is asked before the look");
    let (place, refused) = w.looked(WayIn::Ask);
    let Place::Link(href) = place else {
        panic!("a room by its address");
    };
    assert!(href.contains("far") && href.contains("one.example"));
    assert!(!refused);
    let question = w.question().expect("the question");
    let said = tree(&mut w);
    assert!(said.contains("Ask to join Garden"), "{said}");
    assert!(!said.contains('\u{202e}'), "nothing turns the text around");
    assert!(question.named && !question.sending);
    assert_eq!(question.reason_chars, "We met at the fair".chars().count());
    w.keys("enter");
    assert!(w.sent_nothing(), "enter alone sends nothing");

    w.keys("y");
    assert!(w.question().expect("it waits").sending);
    w.keys("y");
    let (_, reason, confirmed) = w.knocked(Ok(DOOR));
    assert_eq!((reason.as_str(), confirmed), ("We met at the fair", true));
    // The one looked at, which an address may not lead to any more.
    assert_eq!(w.asked(|asked| asked.named.pop()), Some(Some(DOOR)));
    assert!(w.question().is_none());
    w.rooms(&[(HOME, Membership::Joined), (DOOR, Membership::Knocked)]);
    assert_eq!(w.page(), (Some(DOOR), Some(("asked", None))));
    assert_eq!(w.said(), "Asked to join the room");
}

/// `--yes` is the user's agreement: the request goes out once the look is
/// back.
#[gpui::test]
fn a_command_that_agrees_asks_nothing(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.command("/knock --yes --reason hello #garden:example.org");
    w.looked(WayIn::Ask);
    let (_, reason, confirmed) = w.knocked(Ok(DOOR));
    assert_eq!((reason.as_str(), confirmed), ("hello", true));
}

/// In the field for the reason, a letter is text and no answer. `escape`
/// goes back to the buttons, and there it closes the question.
#[gpui::test]
fn letters_in_the_reason_answer_nothing(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.command("/knock #garden:example.org");
    w.looked(WayIn::Ask);
    w.keys("r");
    w.typed("yny");
    assert!(w.sent_nothing());
    assert_eq!(w.question().expect("open").reason_chars, 3);
    w.keys("enter");
    assert!(w.sent_nothing(), "enter leaves the field");
    w.keys("tab");
    w.typed("!");
    w.keys("escape");
    assert!(w.question().is_some(), "escape leaves the field");
    w.keys("escape");
    assert!(w.question().is_none());
    assert!(w.sent_nothing());

    w.command("/knock #garden:example.org");
    w.looked(WayIn::Ask);
    w.keys("r");
    w.typed("hi");
    w.keys("secondary-enter");
    let (_, reason, _) = w.knocked(Ok(DOOR));
    assert_eq!(reason, "hi");
}

/// A request that failed leaves the question with its reason, for another
/// try, and says why.
#[gpui::test]
fn a_request_that_failed_can_be_tried_again(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.command("/knock #garden:example.org hello");
    w.looked(WayIn::Ask);
    w.keys("y");
    w.knocked(Err(KnockError::NotAllowed));
    let question = w.question().expect("it stays");
    assert_eq!((question.sending, question.reason_chars), (false, 5));
    assert_eq!(
        w.said(),
        "The request was not sent: the room does not take requests to join from this account"
    );
    w.keys("y");
    let (_, reason, _) = w.knocked(Err(KnockError::Unclear));
    assert_eq!(reason, "hello");
    assert_eq!(
        w.said(),
        "No answer came back: the request may have been sent"
    );
}

/// What the homeserver says decides: a room that is open to all is not asked
/// to join, one that shuts the account out says so, and one where the
/// account waits, is invited or is in opens.
#[gpui::test]
fn only_a_room_that_takes_requests_is_asked(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    for (way, said) in [
        (
            WayIn::Join,
            "/knock: this room can be joined without asking",
        ),
        (
            WayIn::Barred,
            "/knock: this account is banned from the room",
        ),
        (
            WayIn::Closed,
            "/knock: the room does not let this account join; it may need an invitation",
        ),
    ] {
        w.command("/knock #garden:example.org");
        w.looked(way);
        assert!(w.question().is_none());
        assert_eq!(w.said(), said);
        assert_eq!(w.page().0, Some(HOME));
        // The command stays, to be changed.
        w.keys("secondary-a backspace");
    }
    w.rooms(&[(HOME, Membership::Joined), (DOOR, Membership::Knocked)]);
    w.command("/knock #garden:example.org");
    w.looked(WayIn::Waiting);
    assert_eq!(w.page(), (Some(DOOR), Some(("asked", None))));
    assert!(w.sent_nothing());
}

/// A join the homeserver forbids leads to the question, with the same link;
/// a join that failed for another reason does not.
#[gpui::test]
fn a_forbidden_join_leads_to_the_question(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.command("/join #garden:example.org");
    let (href, done) = w.asked(|asked| asked.links.pop()).expect("a join");
    done.send(Err(LinkError::JoinForbidden)).expect("it waits");
    w.cx.run_until_parked();
    assert_eq!(w.looked(WayIn::Ask), (Place::Link(href), true));
    assert!(w.question().is_some());
    w.keys("n");

    w.command("/join #garden:example.org");
    let (_, done) = w.asked(|asked| asked.links.pop()).expect("a join");
    done.send(Err(LinkError::JoinFailed)).expect("it waits");
    w.cx.run_until_parked();
    assert!(w.asked(|asked| asked.looks.is_empty()));
}

/// The user went on to something else before the homeserver answered: no
/// question takes their keys.
#[gpui::test]
fn a_late_answer_takes_no_keys(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.command("/knock #garden:example.org");
    w.typed(" and more");
    w.looked(WayIn::Ask);
    assert!(w.question().is_none());
    assert!(w.said().contains("went on to something else"));
}

/// A link the user pressed leads to the question only where they stay: once
/// they have begun to type, neither the refused join nor the homeserver's
/// word about the room takes their keys, and a `y` stays text.
#[gpui::test]
fn a_link_asks_nobody_who_has_begun_to_type(cx: &mut TestAppContext) {
    const LINK: &str = "https://matrix.to/#/#garden:example.org";
    let mut w = Window::new(cx);
    let press = |w: &mut Window<'_>| {
        w.workspace.update_in(w.cx, |ws, window, cx| {
            ws.sync_focus(window, cx);
            let panel = ws.layout.focused_panel().raw();
            ws.send_link(panel, 0, LINK.to_owned(), Agreed::To(None), window, cx);
        });
        w.cx.run_until_parked();
    };
    let refuse = |w: &mut Window<'_>| {
        let (_, done) = w.asked(|asked| asked.links.pop()).expect("a join");
        done.send(Err(LinkError::JoinForbidden)).expect("it waits");
        w.cx.run_until_parked();
    };
    let write = |w: &mut Window<'_>, text: &str| {
        w.workspace.update_in(w.cx, |ws, window, cx| {
            let at = ws.messages_at(ws.layout.focused_panel());
            ws.focus_composer_at(at.expect("a composer"), window, cx);
        });
        w.cx.run_until_parked();
        w.typed(text);
    };
    press(&mut w);
    refuse(&mut w);
    assert_eq!(w.looked(WayIn::Ask), (Place::Link(LINK.to_owned()), true));
    assert!(w.question().is_some(), "who stayed is asked");
    w.keys("n");

    // While the join was under way.
    press(&mut w);
    write(&mut w, "oka");
    refuse(&mut w);
    assert!(w.asked(|asked| asked.looks.is_empty()));
    assert!(w.said().contains("went on to something else"));

    // While the homeserver was asked about the room.
    press(&mut w);
    refuse(&mut w);
    write(&mut w, "y");
    w.looked(WayIn::Ask);
    assert!(w.question().is_none());
    w.typed("y");
    assert!(w.sent_nothing());
    assert!(w.said().contains("went on to something else"));
}

/// What became of a request says nothing about an invitation that comes
/// after the account was in the room.
#[gpui::test]
fn a_later_invitation_answers_no_request(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let let_in = |w: &mut Window<'_>| w.workspace.update(w.cx, |ws, _| ws.was_let_in(0, DOOR));
    w.rooms(&[(HOME, Membership::Joined), (DOOR, Membership::Knocked)]);
    w.told(AccountEvent::Answered(Answered {
        room: DOOR,
        outcome: Outcome::LetIn,
        reason: None,
    }));
    for (membership, answers) in [
        (Membership::Invited, true),
        (Membership::Joined, false),
        (Membership::Invited, false),
    ] {
        w.rooms(&[(HOME, Membership::Joined), (DOOR, membership)]);
        assert_eq!(let_in(&mut w), answers);
    }
}

/// The page of a request that waits withdraws it; one that was turned down
/// says so and asks again about the same room, and one from which the
/// account was banned does not.
#[gpui::test]
fn the_page_says_what_became_of_a_request(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.rooms(&[(HOME, Membership::Joined), (DOOR, Membership::Knocked)]);
    w.open(DOOR);
    assert_eq!(w.page(), (Some(DOOR), Some(("asked", None))));
    w.cx.dispatch_action(crate::workspace::membership_actions::WithdrawRequest);
    w.cx.run_until_parked();
    assert_eq!(w.asked(|asked| asked.withdrawn), 1);
    assert_eq!(w.page().0, Some(HOME), "a room given up closes");

    w.rooms(&[(HOME, Membership::Joined), (DOOR, Membership::Knocked)]);
    w.open(DOOR);
    let ended = |outcome, reason: Option<&str>| {
        AccountEvent::Answered(Answered {
            room: DOOR,
            outcome,
            reason: reason.map(str::to_owned),
        })
    };
    w.told(ended(Outcome::TurnedDown, Some("Full")));
    w.rooms(&[(HOME, Membership::Joined)]);
    assert_eq!(w.page(), (Some(DOOR), Some(("gone", Some("turned_down")))));
    assert_eq!(w.said(), "Your request to join a room was turned down");
    let name = w
        .workspace
        .update(w.cx, |ws, _| ws.accounts[0].room_name(DOOR));
    assert_eq!(name, entry(DOOR, Membership::Knocked).name, "still named");
    w.keys("a");
    assert_eq!(w.looked(WayIn::Ask), (Place::Room(DOOR), true));
    assert!(w.question().is_some(), "it asks again");
    w.keys("n");

    w.told(ended(Outcome::Banned, None));
    w.keys("a");
    w.cx.dispatch_action(knocking::AskToJoin);
    w.cx.run_until_parked();
    // The action by name still asks the homeserver, which says no.
    w.looked(WayIn::Barred);
    assert!(w.question().is_none());
}

fn person(user: u64) -> Person {
    Person {
        user: UserKey(user),
        name: format!("Guest {user}"),
        id: Some(format!("@guest{user}:example.org")),
        face: Face::default(),
    }
}

fn asking(people: &[u64], start: bool) -> RoomRequests {
    RoomRequests {
        room: HOME,
        shared: 70,
        people: people
            .iter()
            .map(|user| Request {
                person: person(*user),
                shared: user + 100,
                reason: Some("Please".to_owned()),
                cut: false,
                at: 1,
                told: true,
                lets_in: true,
                turns_down: true,
                bans: true,
            })
            .collect(),
        told: people.iter().map(|user| user + 100).collect(),
        total: people.len(),
        start,
        notices: Some(Notices {
            settings: NotifySettings {
                enabled: true,
                content: ContentLevel::Full,
                images: false,
                show_account: true,
                from_own_accounts: false,
                encrypted_text: false,
                show_room: true,
                do_not_disturb: false,
            },
            hours: QuietHours {
                on: false,
                from: 0,
                to: 0,
                days: [false; 7],
                whole_days: [false; 7],
            },
            wanted: true,
        }),
    }
}

/// The levels an account tells of: that of the room at home.
fn levels(level: Level) -> AccountEvent {
    let from = LevelFrom::Room;
    AccountEvent::Levels(vec![(HOME, RoomLevel { level, from })])
}

/// What a start finds and what comes in a muted room is counted and brings
/// no notification; somebody new brings one that names nobody, and no
/// second one comes until the user has seen the list.
#[gpui::test]
fn a_notification_comes_once_until_the_user_looks(cx: &mut TestAppContext) {
    const TEXT: &str = "Someone asks to join a room";
    let mut w = Window::new(cx);
    w.told(AccountEvent::Requests(asking(&[1], true)));
    assert_eq!(w.requests()[0].people, [1]);
    assert_eq!(w.posted(), None, "a start brings none");
    w.told(levels(Level::Mute));
    w.told(AccountEvent::Requests(asking(&[2, 1], false)));
    assert_eq!(w.posted(), None, "a muted room brings none");
    w.told(levels(Level::Mentions));
    assert_eq!(w.requests()[0].total, 2);

    // The tests' process posts none to the system, and counts it.
    let count = |w: &mut Window<'_>| {
        let (_, posted, withheld) = w.cx.update(|_, cx| crate::notify::counts(cx));
        posted + withheld
    };
    let before = count(&mut w);
    w.told(AccountEvent::Requests(asking(&[3, 2, 1], false)));
    assert_eq!(w.posted(), Some((TEXT.to_owned(), String::new())));
    assert_eq!(count(&mut w), before + 1);
    w.told(AccountEvent::Requests(asking(&[4, 3, 2, 1], false)));
    assert_eq!(count(&mut w), before + 1, "one until the user looks");

    // The notification opens the list, and seeing it is the look, once the
    // window is in front.
    w.cx.update(|window, _| window.activate_window());
    w.cx.dispatch_action(crate::notify::actions::Open { id: None });
    w.cx.run_until_parked();
    let shows = w
        .workspace
        .update(w.cx, |ws, _| ws.shown_membership(ws.layout.focused_panel()));
    assert_eq!(shows, Some(members::Membership::Asking));
    w.open(HOME);
    w.told(AccountEvent::Requests(asking(&[5, 4, 3], false)));
    assert_eq!(count(&mut w), before + 2);
    w.workspace.update(w.cx, |ws, _| ws.looked_at_requests());
    w.told(AccountEvent::Requests(asking(&[6, 5, 4, 3], false)));
    assert_eq!(count(&mut w), before + 3, "the inbox is a look too");

    w.told(AccountEvent::Requests(asking(&[], false)));
    assert_eq!(w.requests().len(), 0);
}

/// Somebody new brings a notification again after the user has looked at a
/// list that had nobody left on it.
#[gpui::test]
fn an_empty_list_can_be_looked_at(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let count = |w: &mut Window<'_>| {
        let (_, posted, withheld) = w.cx.update(|_, cx| crate::notify::counts(cx));
        posted + withheld
    };
    let before = count(&mut w);
    w.told(AccountEvent::Requests(asking(&[1], false)));
    w.told(AccountEvent::Requests(asking(&[], false)));
    assert_eq!(count(&mut w), before + 1);
    w.workspace.update_in(w.cx, |ws, window, cx| {
        window.activate_window();
        ws.open_requests(0, HOME, window, cx);
    });
    w.cx.run_until_parked();
    w.open(HOME);
    w.told(AccountEvent::Requests(asking(&[2], false)));
    assert_eq!(count(&mut w), before + 2);
}

/// An answer goes the one way acts on people go, in the request's room, to
/// those alone who still ask.
#[gpui::test]
fn requests_are_answered_as_people_are_acted_on(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.told(AccountEvent::Requests(asking(&[1, 2], false)));
    let answer = |w: &mut Window<'_>, act, users: &[u64]| {
        let people: Vec<_> = users.iter().map(|user| (HOME, UserKey(*user))).collect();
        w.workspace.update_in(w.cx, |ws, window, cx| {
            ws.answer_requests(0, act, &people, window, cx);
        });
        w.cx.run_until_parked();
    };
    answer(&mut w, Act::Remove, &[9]);
    assert!(w.asked(|asked| asked.batches.is_empty()));
    answer(&mut w, Act::Invite, &[1, 9]);
    let batch = w.asked(|asked| asked.batches.pop()).expect("one batch");
    assert_eq!(batch.act, Act::Invite);
    let pairs: Vec<_> = batch.pairs.iter().map(|p| (p.room, p.user)).collect();
    assert_eq!(pairs, [(HOME, UserKey(1))]);
}

/// The members view on those who ask to join `HOME`, one of them with a
/// reason, for an account whose power there is `power`.
fn members_asking(cx: &mut TestAppContext, power: i64) -> Window<'_> {
    let mut w = Window::new(cx);
    w.told(AccountEvent::Requests(asking(&[1], true)));
    w.workspace.update_in(w.cx, |ws, window, cx| {
        ws.open_requests(0, HOME, window, cx);
    });
    w.cx.run_until_parked();
    w.told(AccountEvent::Members(MembersEvent::List {
        room: HOME,
        outcome: Ok(vec![Member {
            user: UserKey(1),
            display_name: Some("Guest".to_owned()),
            user_id: "@guest1:example.org".to_owned(),
            own: false,
            membership: members::Membership::Asking,
            power: members::Power::Level(0),
            listed: false,
            role: members::Role::User,
            reason: Some("We met\nat the \u{202e}fair".to_owned()),
            face: Face::default(),
        }]),
        rest: members::Rest::Nothing,
        rights: Some(Rights {
            own: Own {
                joined: true,
                power: Power::Level(power),
            },
            needs: Needs {
                invite: 0,
                kick: 50,
                ban: 50,
                power_levels: 100,
            },
            users_default: 0,
            deletes: true,
        }),
    }));
    w
}

fn tree(w: &mut Window<'_>) -> String {
    w.cx.update(|window, _| window.debug_a11y_tree_json())
        .expect("a reader is connected")
}

/// The members view says why somebody asks, in the row's label too, and
/// the row's buttons let them in or turn them down.
#[gpui::test]
fn the_members_view_shows_the_reason_and_answers(cx: &mut TestAppContext) {
    let mut w = members_asking(cx, 100);
    let said = tree(&mut w);
    assert!(said.contains("Guest, user, reason: We met"), "{said}");
    assert!(!said.contains('\u{202e}'), "nothing turns the text around");

    click(w.cx, ".member.1.let_in");
    let batch = w.asked(|asked| asked.batches.pop()).expect("one batch");
    assert_eq!(batch.act, Act::Invite);
    let pairs: Vec<_> = batch.pairs.iter().map(|p| (p.room, p.user)).collect();
    assert_eq!(pairs, [(HOME, UserKey(1))]);
}

/// The other button turns them down.
#[gpui::test]
fn a_row_turns_down_who_asks(cx: &mut TestAppContext) {
    let w = members_asking(cx, 100);
    click(w.cx, ".member.1.remove");
    let batch = w.asked(|asked| asked.batches.pop()).expect("one batch");
    assert_eq!(batch.act, Act::Remove);
    assert_eq!(batch.pairs.len(), 1);
}

/// The question says what the act is for the person as they are now: who
/// has joined since the list came is removed, not turned down.
#[gpui::test]
fn the_question_names_the_act_as_it_is_now(cx: &mut TestAppContext) {
    use kyubi_core::room_list::Membership as Now;
    for (now, title) in [
        (Now::Knocked, "Turn down Guest"),
        (Now::Joined, "Remove Guest"),
    ] {
        let mut w = members_asking(cx, 100);
        click(w.cx, ".member.1.remove");
        let answers = w.asked(|asked| asked.answers.pop()).expect("one batch");
        let question = ActQuestion {
            room: HOME.0,
            user: 1,
            act: Act::Remove,
            membership: Some(now),
            lasting: None,
        };
        answers.send((0, Answer::Asks(question))).expect("it waits");
        drop(answers);
        w.cx.run_until_parked();
        let said = tree(&mut w);
        assert!(said.contains(title), "{said}");
        assert_eq!(
            said.contains("They can ask again."),
            now == Now::Knocked,
            "{said}"
        );
    }
}

/// An account that may only invite has no button to turn people down.
#[gpui::test]
fn a_row_leaves_out_what_the_account_may_not_do(cx: &mut TestAppContext) {
    let mut w = members_asking(cx, 0);
    let said = tree(&mut w);
    assert!(said.contains("Let in"), "{said}");
    assert!(!said.contains("Turn down"), "{said}");
}

/// An account that itself asks to join a room is not shown who else does.
#[gpui::test]
fn who_asks_is_for_members(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.rooms(&[(HOME, Membership::Joined), (DOOR, Membership::Knocked)]);
    w.open(DOOR);
    w.cx.dispatch_action(crate::workspace::members::actions::OpenRequests);
    w.cx.run_until_parked();
    assert_eq!(w.page().0, Some(DOOR));
    assert_eq!(w.said(), "Refused: the account is not in this room yet");
}

/// The question asked through the automation is the one a key asks.
#[gpui::test]
fn the_command_runs_by_name(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.cx.dispatch_action(composer::RunCommand {
        line: "/knock #garden:example.org".to_owned(),
    });
    w.cx.run_until_parked();
    w.looked(WayIn::Ask);
    w.cx.dispatch_action(knocking::question::Confirm);
    w.cx.run_until_parked();
    let (_, reason, confirmed) = w.knocked(Ok(DOOR));
    assert_eq!((reason.as_str(), confirmed), ("", true));
}
