// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the slash commands (D460 to D462), typed into a composer
//! as a person does, with a fake account that keeps what it is asked: what
//! is sent and what is not, the menu and the line over the composer, and
//! that nothing is joined or left before the question that lists the rooms
//! is answered.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

use eyeball_im::VectorDiff;
use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::{OpenKind, PanelId};
use kyubi_core::membership::{LeaveNotice, Return};
use kyubi_core::moderation::{self, Act, ActQuestion, EditRefusal, Needs, Own};
use kyubi_feature_api::host::Broadcast;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command, Tab};
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::history_share::HistoryCommand;
use kyubi_matrix::account::links::{LinkCommand, LinkError, LinkOutcome, LinkTarget};
use kyubi_matrix::account::members::{self, Candidate, Member, MembersCommand, Mentionable};
use kyubi_matrix::account::membership::{
    ChangeMembership, MembershipAsk, MembershipChange, MembershipError, MembershipOutcome,
};
use kyubi_matrix::account::mentions::{DraftText, MentionTo, SentAs};
use kyubi_matrix::account::moderation::{Answer, Batch, Failure, ModerationCommand, Rights};
use kyubi_matrix::account::own_member::{OwnChange, OwnChanged, OwnError};
use kyubi_matrix::account::resend_state::{ResendError, Resent};
use kyubi_matrix::account::room_admin::{EditAnswer, RoomEdit};
use kyubi_matrix::account::rows::{Membership, RoomEntry, RoomKey, UserKey};
use kyubi_matrix::reason::Reason;
use kyubi_matrix::storage::AcctId;

use super::super::link_opener::actions as link;
use super::super::{CommandSnap, RoomsSnap, Workspace};
use super::message_edit::own;
use super::{draft, workspace};
use crate::accounts::composer;
use crate::snapshot::ModelSnap;
use crate::workspace::ActingSnap;
use crate::workspace::{room_commands_actions as rooms, tasks_actions};

mod deleting;
mod joined;
mod own_member;
mod share_ahead;
mod share_history;
mod silly;
mod whois;

/// What the fake account was asked, and what it answers next.
#[derive(Default)]
struct Asked {
    sent: Vec<DraftText>,
    /// Each link opened, and whether the user agreed.
    links: Vec<(String, bool)>,
    /// The answers to those, in order.
    opens: VecDeque<LinkOutcome>,
    /// Each room left, and whether the user agreed.
    leaves: Vec<(RoomKey, bool)>,
    /// The answers to those that were agreed to.
    left: VecDeque<MembershipOutcome>,
    /// The lists of people it was asked about without acting.
    planned: Vec<Batch>,
    /// Those it was told to act on.
    acted: Vec<Batch>,
    /// What it says of some people, asked or told to act, instead of what the
    /// core would.
    judges: HashMap<UserKey, Answer>,
    /// Whether it may not delete what others wrote.
    no_deleting: bool,
    /// The lists it was told to act on, which a test answers; `None` where
    /// they are done at once.
    slow: Option<Vec<deleting::Acting>>,
    /// Each search for who came into rooms, and what the next ones find;
    /// one without an answer stays open.
    joins: Vec<joined::Joining>,
    /// The rooms whose members were read for a pattern.
    read: Vec<RoomKey>,
    /// Each change of a room, and whether it was made or only asked about.
    changed: Vec<(RoomKey, RoomEdit, bool)>,
    /// The rooms whose encrypted state is sent again, which only [`HOME`]
    /// has.
    resent: Vec<RoomKey>,
    /// The reasons the links and the leaves came with.
    why: Vec<String>,
    /// The searches for messages and the deletions, which a test answers.
    searches: Vec<deleting::Searching>,
    deletions: Vec<deleting::Deletion>,
    /// The changes of the account's own name and picture, and what the next
    /// is answered.
    own: Vec<(RoomKey, OwnChange)>,
    own_refused: bool,
    /// The shares, takes and refusals of older messages, which a test
    /// answers.
    history: Vec<HistoryCommand>,
    /// The rooms it was told the user went to, and those they left.
    visits: Vec<RoomKey>,
    gone_from: Vec<RoomKey>,
    /// What waits for its answer; `None` where everything is answered at
    /// once.
    late: Option<Vec<Command>>,
}

/// The rights of an account that may do anything below its own power of
/// 100, in rooms where everyone has none.
pub(super) fn rights() -> Rights {
    Rights {
        own: Own {
            joined: true,
            power: moderation::Power::Level(100),
        },
        needs: Needs {
            invite: 0,
            kick: 50,
            ban: 50,
            power_levels: 100,
        },
        users_default: 0,
        deletes: true,
    }
}

/// What an ordinary member may do in the same room.
pub(crate) fn ordinary() -> Rights {
    let mut rights = rights();
    rights.own.power = moderation::Power::Level(0);
    rights
}

fn member(user: u64, id: &str, membership: members::Membership) -> Member {
    Member {
        user: UserKey(user),
        display_name: None,
        user_id: id.to_owned(),
        own: user == 9,
        membership,
        power: members::Power::Level(if user == 9 { 100 } else { 0 }),
        listed: user == 9,
        role: members::Role::User,
        reason: None,
        face: Face::default(),
    }
}

/// Everybody of a room: two of one server, one of another who is banned, and
/// the account itself.
fn everybody() -> Vec<Member> {
    vec![
        member(1, "@carol:example.org", members::Membership::Joined),
        member(5, "@a:spam.example", members::Membership::Joined),
        member(6, "@b:spam.example", members::Membership::Invited),
        member(7, "@c:spam.example", members::Membership::Banned),
        member(9, "@me:spam.example", members::Membership::Joined),
    ]
}

/// What the core says of an act on one of `batch`, as the actor asks it.
fn judged(batch: &Batch, at: usize) -> Answer {
    let pair = &batch.pairs[at];
    let asks =
        matches!(batch.act, Act::Remove | Act::Ban) || batch.pairs.len() > 1 || batch.pattern;
    let question = ActQuestion {
        room: pair.room.0,
        user: pair.user.0,
        act: batch.act,
        membership: Some(Membership::Joined),
        lasting: None,
    };
    if asks && !batch.yes && pair.agreed != Some(question) {
        Answer::Asks(question)
    } else {
        Answer::Ready
    }
}

impl Asked {
    fn judge(&self, batch: &Batch, at: usize) -> Answer {
        let told = self.judges.get(&batch.pairs[at].user);
        told.copied().unwrap_or_else(|| judged(batch, at))
    }

    fn moderate(&mut self, command: ModerationCommand) {
        match command {
            ModerationCommand::Person { id, done } => {
                let user = match id.as_str() {
                    "@carol:example.org" => Some(UserKey(1)),
                    "@dave:example.org" => Some(UserKey(2)),
                    _ => None,
                };
                let _answered = done.send(user);
            }
            ModerationCommand::ResendState { room, done, .. } => {
                self.resent.push(room);
                let _answered = done.send(if room == HOME {
                    Ok(Resent {
                        sent: 2,
                        ..Resent::default()
                    })
                } else {
                    Err(ResendError::NotEncrypted)
                });
            }
            ModerationCommand::Rights { done, .. } => {
                let mut rights = rights();
                rights.deletes = !self.no_deleting;
                let _answered = done.send(Some(rights));
            }
            ModerationCommand::Plan { batch, answers, .. } => {
                for at in 0..batch.pairs.len() {
                    let _answered = answers.send((at, self.judge(&batch, at)));
                }
                self.planned.push(batch);
            }
            ModerationCommand::Act {
                batch,
                stop,
                answers,
            } if self.slow.is_some() => {
                let acting = deleting::Acting {
                    batch,
                    stop,
                    answers,
                };
                self.slow.get_or_insert_default().push(acting);
            }
            ModerationCommand::Act { batch, answers, .. } => {
                let mut went = false;
                for at in 0..batch.pairs.len() {
                    let answer = match self.judge(&batch, at) {
                        Answer::Ready => Answer::Done,
                        asks => asks,
                    };
                    went |= answer == Answer::Done;
                    let _answered = answers.send((at, answer));
                }
                if went {
                    self.acted.push(batch);
                }
            }
            ModerationCommand::Edit {
                changes,
                dry,
                answers,
                ..
            } => {
                for (at, change) in changes.into_iter().enumerate() {
                    // The shed is not the account's to change.
                    let answer = match (change.room, dry) {
                        (SHED, _) => EditAnswer::Refused(EditRefusal::Level(50)),
                        (_, true) => EditAnswer::Ready,
                        (_, false) => EditAnswer::Done,
                    };
                    let _answered = answers.send((at, answer));
                    self.changed.push((change.room, change.edit, !dry));
                }
            }
            ModerationCommand::Own {
                room, change, done, ..
            } => {
                self.own.push((room, change));
                let came = if self.own_refused {
                    Err(OwnError::NotJoined)
                } else {
                    Ok(OwnChanged::Done)
                };
                let _answered = done.send(came);
            }
            ModerationCommand::FindArrivals { search, stop, done } => {
                self.joins.push(joined::Joining { search, stop, done });
            }
            ModerationCommand::FindMessages { search, stop, told } => {
                self.searches
                    .push(deleting::Searching { search, stop, told });
            }
            ModerationCommand::DeleteMessages {
                batch,
                stop,
                answers,
            } => {
                let deletion = deleting::Deletion {
                    batch,
                    stop,
                    answers,
                };
                self.deletions.push(deletion);
            }
            _ => {}
        }
    }
}

struct Commanded {
    acct: AcctId,
    asked: Arc<Mutex<Asked>>,
}

/// What the account was asked. Its panic is the test's.
fn lock(asked: &Mutex<Asked>) -> MutexGuard<'_, Asked> {
    asked.lock().expect("one test")
}

impl AccountHandle for Commanded {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut asked = lock(&self.asked);
        match (&mut asked.late, &command) {
            (
                Some(late),
                Command::Members(MembersCommand::Everybody { .. })
                | Command::Moderation(_)
                | Command::Links(_)
                | Command::ChangeMembership(_),
            ) => late.push(command),
            _ => asked.answer(command),
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

impl Asked {
    fn answer(&mut self, command: Command) {
        let asked = self;
        match command {
            Command::Members(MembersCommand::Mentionable { done, .. }) => {
                let _answered = done.send(Some(Mentionable {
                    people: vec![Candidate {
                        user: UserKey(1),
                        display_name: Some("Carol".to_owned()),
                        user_id: "@carol:example.org".to_owned(),
                        face: Face::default(),
                    }],
                    everyone: true,
                    banned: vec![Candidate {
                        user: UserKey(7),
                        display_name: Some("Mallory".to_owned()),
                        user_id: "@c:spam.example".to_owned(),
                        face: Face::default(),
                    }],
                    whole: true,
                }));
            }
            Command::Members(MembersCommand::Everybody { room, done }) => {
                asked.read.push(room);
                let _answered = done.send(Some(everybody()));
            }
            Command::Moderation(command) => asked.moderate(command),
            Command::ShareHistory(HistoryCommand::Visited { room }) => asked.visits.push(room),
            Command::ShareHistory(HistoryCommand::Left { room }) => asked.gone_from.push(room),
            Command::ShareHistory(command) => asked.history.push(command),
            Command::SendText { body, done, .. } => {
                asked.sent.push(body);
                let _answered = done.send(Ok(()));
            }
            Command::Links(LinkCommand::Open {
                href,
                confirmed,
                reason,
                own: None,
                done,
            }) => {
                asked.why.extend(reason.map(|why| why.text().to_owned()));
                asked.links.push((href, confirmed));
                let answer = asked.opens.pop_front().expect("an answer to a link");
                let _answered = done.send(answer);
            }
            Command::Links(LinkCommand::Person { href, done }) => {
                let whom = match href.rsplit('/').next() {
                    Some("@carol:example.org") => Ok(UserKey(1)),
                    Some("@refused:example.org") => Err(LinkError::Identifier),
                    _ => Ok(STRANGER),
                };
                asked.links.push((href, false));
                let _answered = done.send(whom);
            }
            Command::Links(LinkCommand::Join {
                href, reason, done, ..
            }) => {
                asked.why.extend(reason.map(|why| why.text().to_owned()));
                asked.links.push((href, true));
                let answer = asked.opens.pop_front().expect("an answer to a link");
                let _answered = done.send(match answer {
                    Ok(_) => Ok(()),
                    Err(_) => Err(Failure::Refused),
                });
            }
            Command::ChangeMembership(ChangeMembership {
                room,
                ask: MembershipAsk::Leave,
                confirmed,
                reason,
                done,
                ..
            }) => {
                assert!(confirmed || reason.is_none(), "no reason before the answer");
                asked.why.extend(reason.map(|why| why.text().to_owned()));
                asked.leaves.push((room, confirmed));
                let answer = if confirmed {
                    asked.left.pop_front().unwrap_or(Ok(MembershipChange::Left))
                } else {
                    Ok(MembershipChange::Asks {
                        notice: LeaveNotice {
                            again: Return::ByInvitation,
                            empties: false,
                            last_manager: false,
                        },
                        members_known: true,
                    })
                };
                let _answered = done.send(answer);
            }
            _ => {}
        }
    }
}

const HOME: RoomKey = RoomKey(1);
const GARDEN: RoomKey = RoomKey(2);
const SHED: RoomKey = RoomKey(3);
const SPACE: RoomKey = RoomKey(4);
/// Somebody who is in none of these rooms.
const STRANGER: UserKey = UserKey(40);

fn entry(room: RoomKey, name: &str) -> RoomEntry {
    RoomEntry {
        messages: 0,
        notifications: 0,
        room,
        name: name.to_owned(),
        direct: false,
        highlights: 0,
        everyone: 0,
        silent: 0,
        membership: Membership::Joined,
        space: room == SPACE,
        encrypted: false,
        topic: None,
        face: Face::default(),
        address: format!("#{name}:example.org"),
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
    /// A window on the room `home`, with its composer focused.
    fn new(cx: &'a mut TestAppContext) -> Self {
        let asked = Arc::<Mutex<Asked>>::default();
        let handle = Commanded {
            acct: AcctId::new_random(),
            asked: Arc::clone(&asked),
        };
        let (workspace, cx) = workspace(cx, Arc::new(handle));
        let values: eyeball_im::Vector<_> = [
            entry(HOME, "home"),
            entry(GARDEN, "garden"),
            entry(SHED, "shed"),
            entry(SPACE, "space"),
        ]
        .into_iter()
        .collect();
        workspace.update_in(cx, |ws, window, cx| {
            let diffs = vec![VectorDiff::Reset { values }];
            ws.account_event(0, AccountEvent::Rooms(diffs.clone()), cx);
            let tab = Tab::Outside;
            ws.account_event(0, AccountEvent::TabRooms { tab, diffs }, cx);
            ws.open_room(0, HOME, OpenKind::Target, window, cx);
        });
        cx.run_until_parked();
        let mut window = Self {
            workspace,
            cx,
            asked,
        };
        window.write();
        window
    }

    fn asked(&self) -> MutexGuard<'_, Asked> {
        lock(&self.asked)
    }

    fn focused(&mut self) -> PanelId {
        let workspace = &self.workspace;
        self.cx
            .update(|_, cx| workspace.read(cx).layout.focused_panel())
    }

    fn write(&mut self) {
        self.workspace.update_in(self.cx, |ws, window, cx| {
            let at = ws.messages_at(ws.layout.focused_panel());
            ws.focus_composer_at(at.expect("a composer"), window, cx);
        });
        self.cx.run_until_parked();
    }

    fn typed(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    /// Has the account answer nothing until it is told to.
    fn wait(&mut self) {
        self.asked().late = Some(Vec::new());
    }

    /// Has it answer what waits, and what comes of that at once.
    fn answer(&mut self) {
        {
            let mut asked = self.asked();
            let late = asked.late.take().expect("it waits");
            assert!(!late.is_empty(), "nothing was asked");
            for command in late {
                asked.answer(command);
            }
        }
        self.cx.run_until_parked();
    }

    /// As [`Self::answer`], but what comes of it waits again.
    fn answer_and_wait(&mut self) {
        {
            let mut asked = self.asked();
            for command in asked.late.replace(Vec::new()).expect("it waits") {
                asked.answer(command);
            }
        }
        self.cx.run_until_parked();
    }

    /// Runs `line` as the automation does.
    fn run(&mut self, line: &str) {
        self.cx.dispatch_action(composer::RunCommand {
            line: line.to_owned(),
        });
        self.cx.run_until_parked();
    }

    /// The room of the focused panel.
    fn room(&mut self) -> Option<RoomKey> {
        let here = self.focused();
        let workspace = &self.workspace;
        self.cx
            .update(|_, cx| workspace.read(cx).messages_at(here).map(|at| at.room))
    }

    fn link_asked(&mut self) -> bool {
        let here = self.focused().raw();
        let workspace = &self.workspace;
        self.cx.update(|_, cx| workspace.read(cx).link_asking(here))
    }

    /// Empties the composer.
    fn clear(&mut self) {
        self.write();
        self.keys("secondary-a backspace");
        assert_eq!(self.text(), "");
    }

    fn text(&mut self) -> String {
        let panel = self.focused();
        draft(&self.workspace, self.cx, panel, false)
    }

    /// The status line, or else the notice.
    fn said(&mut self) -> Option<String> {
        self.cx.update(|_, cx| {
            let ws = self.workspace.read(cx);
            let status = ws.status.as_deref().map(str::to_owned);
            status.or_else(|| ws.notice.as_ref().map(ToString::to_string))
        })
    }

    fn snaps(&mut self) -> (Vec<String>, Option<CommandSnap>, Option<RoomsSnap>) {
        let panel = self.focused();
        let workspace = &self.workspace;
        self.cx
            .update(|_, cx| match workspace.read(cx).panel_model(panel, cx) {
                Some(ModelSnap::Timeline {
                    completion,
                    command,
                    rooms,
                    ..
                }) => (
                    completion.map_or_default(|menu| menu.entries),
                    command.map(|c| *c),
                    rooms.map(|r| *r),
                ),
                _ => panic!("no timeline is focused"),
            })
    }

    fn offered(&mut self) -> Vec<String> {
        self.snaps().0
    }

    fn hint(&mut self) -> CommandSnap {
        self.snaps().1.expect("the composer holds a command")
    }

    /// The question before people are acted on.
    fn acting(&mut self) -> Option<ActingSnap> {
        let workspace = &self.workspace;
        self.cx
            .update(|_, cx| workspace.read(cx).snapshot(cx).acting)
    }

    /// The question's stage and how its rooms fare.
    fn question(&mut self) -> Option<(&'static str, Vec<&'static str>)> {
        self.snaps().2.map(|rooms| (rooms.stage, rooms.rooms))
    }
}

/// A command in a message's place sends what it makes; the draft goes once
/// it is queued.
#[gpui::test]
fn a_message_command_sends_its_message(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/me waves");
    w.keys("enter");
    let waves = DraftText {
        sent_as: SentAs::Emote,
        ..DraftText::from("waves")
    };
    assert_eq!(w.asked().sent, [waves]);
    assert_eq!(w.text(), "");
}

/// What is wrong is never sent: a name nobody has, a slash behind a space, a
/// flag the command does not have and a missing message. The draft stays.
#[gpui::test]
fn a_mistake_sends_nothing_and_keeps_the_draft(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    for (typed, said) in [
        (
            "/bann oh well",
            "Refused: there is no command /bann. Did you mean /ban?",
        ),
        (
            "/xyzzy oh well",
            "Refused: there is no command /xyzzy. Start with // to send a message that begins \
             with a slash",
        ),
        (
            " /leave now",
            "Refused: a space stands before /leave. Take it out to run the command, or start \
             with // to send the text",
        ),
        (
            "/leave --dryrun",
            "Refused: /leave: it has no flag --dryrun; did you mean --dry-run?",
        ),
        ("/me ", "Refused: /me: write <what you do> behind it"),
        (
            "/leave garden",
            "Refused: /leave: it takes rooms alone: a room from the menu, or a whole address. A \
             reason goes behind --reason, in \"quotes\"",
        ),
        (
            "/invite @carol:example.org #garden:example.org",
            "Refused: /invite: the text behind the people is the reason, and this one starts as a \
             person or a room does. Name a room behind --in, and put such a reason behind \
             --reason",
        ),
    ] {
        w.typed(typed);
        w.keys("escape");
        w.write();
        w.keys("enter");
        assert_eq!(w.said().as_deref(), Some(said));
        assert_eq!(w.text(), typed);
        w.clear();
    }
    let asked = w.asked();
    assert!(asked.sent.is_empty() && asked.leaves.is_empty() && asked.links.is_empty());
}

/// The menu completes names, flags and rooms, and the line under it shows
/// how the command is written, where the caret is in it and what is wrong.
#[gpui::test]
fn a_command_completes_and_explains_itself(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/lea");
    assert_eq!(
        w.offered(),
        ["/leave, Leave this room, or the rooms you name"]
    );
    w.keys("tab");
    assert_eq!(w.text(), "/leave ");
    let hint = w.hint();
    assert_eq!(
        hint.usage,
        "/leave [<room>]... [-r|--reason <text>] [-n|--dry-run]"
    );
    assert_eq!(hint.here.as_deref(), Some("[<room>]..."));
    assert_eq!(hint.problem, None);
    assert!(w.offered().is_empty(), "an empty place waits for tab");
    w.typed("--");
    assert_eq!(w.offered().len(), 2);
    w.typed("d");
    assert_eq!(w.offered(), ["--dry-run, Only show what would happen"]);
    w.keys("tab");
    assert_eq!(w.text(), "/leave --dry-run ");
    w.typed("--yes ");
    assert_eq!(
        w.hint().problem.as_deref(),
        Some("it has no flag --yes; it has --reason, --dry-run")
    );
    w.clear();
    // By another name, and a name typed whole is run and not completed.
    w.typed("/par");
    assert_eq!(
        w.offered(),
        ["/leave, Leave this room, or the rooms you name"]
    );
    w.typed("t");
    assert!(w.offered().is_empty(), "enter runs it");
    w.clear();
    for typed in ["/msg ", "/dm "] {
        w.typed(typed);
        w.keys("tab");
        assert_eq!(w.offered(), ["Carol"], "{typed}");
        w.clear();
    }
    // A person a command is about is never everybody.
    w.typed("/msg @");
    assert_eq!(w.offered(), ["Carol"]);
    w.keys("enter");
    assert_eq!(w.text(), "/msg @Carol ");
    assert_eq!(w.hint().here.as_deref(), Some("[<message>]"));
}

/// `/leave` tells what is lost and lists the rooms, and leaves none before
/// the answer; then one after the other, and one that fails is told.
#[gpui::test]
fn leaving_several_rooms_asks_once(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.asked().left = VecDeque::from([Ok(MembershipChange::Left), Err(MembershipError::NotAllowed)]);
    w.typed("/leave #garden:example.org #shed:example.org #garden:example.org");
    w.keys("enter");
    let checked = [(GARDEN, false), (SHED, false)];
    assert_eq!(w.asked().leaves, checked, "each room once");
    assert_eq!(w.question(), Some(("asked", vec!["warned", "warned"])));
    assert_eq!(w.text(), "");
    w.keys("enter");
    assert_eq!(w.asked().leaves, checked, "enter alone never leaves");
    w.keys("y");
    assert_eq!(w.asked().leaves[2..], [(GARDEN, true), (SHED, true)]);
    assert_eq!(w.question(), Some(("finished", vec!["done", "failed"])));
    assert_eq!(w.said().as_deref(), Some("Left 1 room, 1 failed"));
    w.keys("escape");
    assert_eq!(w.question(), None);
}

/// `--dry-run` shows the rooms and has no way on; a space and a room the
/// account does not have are refused; `escape` leaves nothing.
#[gpui::test]
fn a_dry_run_leaves_nothing(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/leave -n");
    w.keys("enter");
    assert_eq!(w.question(), Some(("asked", vec!["warned"])));
    w.keys("y");
    assert_eq!(w.question(), None);
    assert_eq!(w.text(), "/leave -n", "it stays, to be run for real");
    w.write();
    w.clear();
    w.typed("/leave");
    w.keys("enter");
    w.keys("escape");
    assert_eq!(w.question(), None);
    assert_eq!(w.asked().leaves, [(HOME, false), (HOME, false)]);
    for (typed, said) in [
        (
            "/leave #space:example.org",
            "Refused: /leave: one of them is a space, which is left from the navigator",
        ),
        (
            "/leave #garden:example.org #far:example.org",
            "Refused: /leave: this account is in no room of one of those addresses",
        ),
    ] {
        w.write();
        w.typed(typed);
        w.keys("enter");
        assert_eq!(w.said().as_deref(), Some(said));
        assert_eq!(w.question(), None);
        w.clear();
    }
    assert_eq!(w.asked().leaves.len(), 2);
}

/// One room is joined and opened at once; several are listed first, and
/// `--yes` is the answer in advance.
#[gpui::test]
fn joining_several_rooms_asks_once(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let joined = |room| Ok(LinkTarget::Room { room, event: None });
    w.asked().opens = VecDeque::from([joined(GARDEN), Err(LinkError::JoinFailed)]);
    w.typed("/join #a:example.org #b:example.org");
    w.keys("enter");
    assert_eq!(w.question(), Some(("asked", vec!["listed", "listed"])));
    assert!(w.asked().links.is_empty(), "nothing before the answer");
    w.keys("y");
    let agreed: Vec<bool> = w.asked().links.iter().map(|(_, agreed)| *agreed).collect();
    assert_eq!(agreed, [true, true]);
    assert_eq!(w.question(), Some(("finished", vec!["done", "failed"])));
    w.keys("escape");

    w.asked().opens = VecDeque::from([joined(GARDEN), joined(SHED)]);
    w.write();
    w.typed("/join -y #a:example.org #b:example.org");
    w.keys("enter");
    assert_eq!(w.asked().links.len(), 4);
    assert_eq!(w.question(), None);
    assert_eq!(w.said().as_deref(), Some("Joined 2 rooms"));

    w.asked().opens = VecDeque::from([joined(SHED)]);
    w.write();
    w.typed("/join --via one.example --via two.example !far:example.org");
    w.keys("enter");
    let last = w.asked().links.last().expect("a link").0.clone();
    assert!(last.ends_with("?via=one.example&via=two.example"));
    let here = w.focused();
    let room = w
        .workspace
        .update(w.cx, |ws, _| ws.messages_at(here).map(|at| at.room));
    assert_eq!(room, Some(SHED));
}

/// The question shows the reason `/leave` was given, in a field where it can
/// be changed; `enter` in the field leaves nothing, and each room left gets
/// what stands there then.
#[gpui::test]
fn each_room_left_is_told_why(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let chars = |w: &mut Window<'_>| w.snaps().2.expect("the question").reason_chars;
    w.typed("/leave #garden:example.org #shed:example.org -r \"moving on\"");
    w.keys("enter");
    assert_eq!(w.said(), None);
    assert_eq!(chars(&mut w), Some(9));
    w.keys("r");
    w.typed(", bye");
    w.keys("enter");
    assert_eq!(chars(&mut w), Some(14));
    assert!(w.asked().leaves.iter().all(|(_, agreed)| !agreed));
    w.keys("tab");
    w.typed("y");
    assert_eq!(chars(&mut w), Some(15), "a letter in the field is text");
    w.keys("backspace escape");
    assert!(w.question().is_some(), "escape leaves the field first");
    w.keys("y");
    assert_eq!(w.asked().why, ["moving on, bye", "moving on, bye"]);
    assert_eq!(w.question(), None);

    // Without one, one can be given in the question, and sent from it.
    w.write();
    w.run("/leave #garden:example.org");
    assert_eq!(chars(&mut w), Some(0));
    w.keys("tab");
    w.typed("  so long ");
    w.keys("secondary-enter");
    assert_eq!(w.asked().why[2..], ["so long"]);

    // A dry run sends none, so it asks for none.
    w.write();
    w.run("/leave -n -r why #garden:example.org");
    assert_eq!(chars(&mut w), None);
    w.keys("r y");
    assert_eq!(w.asked().why.len(), 3);
}

/// `/join` gives its reason to each room it joins, and is refused where
/// there is no join to give one for.
#[gpui::test]
fn each_room_joined_is_told_why(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let joined = |room| Ok(LinkTarget::Room { room, event: None });
    w.asked().opens = VecDeque::from([joined(GARDEN), joined(SHED), joined(SHED)]);
    w.typed("/join --reason \"by carol\" #a:example.org #b:example.org");
    w.keys("enter y");
    assert_eq!(w.asked().why, ["by carol", "by carol"]);
    w.keys("escape");
    w.run("/join --reason=hello #c:example.org");
    assert_eq!(w.asked().why[2..], ["hello"]);
    let links = w.asked().links.len();
    for line in [
        "/join -r hello #garden:example.org",
        "/join -r hello #garden:example.org #d:example.org",
    ] {
        w.run(line);
        assert_eq!(
            w.said().as_deref(),
            Some(
                "Refused: /join: you are in one of those rooms or invited to it, so there is no \
                 join to give a reason for"
            )
        );
    }
    assert_eq!(w.question(), None);
    assert_eq!(w.asked().links.len(), links);
    // Only blanks are no reason.
    w.asked().opens = VecDeque::from([joined(GARDEN)]);
    w.run("/join -r \" \" #garden:example.org");
    assert_eq!(w.asked().links.len(), links + 1);
    assert_eq!(w.asked().why.len(), 3);
}

/// A command that is asked about again from the background tasks starts with
/// the reason it had.
#[gpui::test]
fn what_is_left_keeps_its_reason(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let joined = |room| Ok(LinkTarget::Room { room, event: None });
    w.asked().opens = VecDeque::from([joined(GARDEN), Err(LinkError::JoinFailed)]);
    w.asked().left = VecDeque::from([Err(MembershipError::NotAllowed)]);
    // One room alone would not be listed.
    for (line, why) in [
        ("/join -r hello #a:example.org #b:example.org", "hello"),
        ("/leave -r bye #garden:example.org #shed:example.org", "bye"),
    ] {
        w.write();
        w.run(line);
        w.keys("y");
        w.keys("escape");
        let task = w.workspace.read_with(w.cx, |ws, _| {
            let tasks = ws.tasks_snap().tasks;
            let left = tasks.iter().find(|t| t.offers.contains(&"try_again"));
            left.map(|task| task.id)
        });
        assert!(task.is_some(), "{line}");
        w.asked().why.clear();
        w.asked().opens = VecDeque::from([joined(SHED)]);
        w.cx.dispatch_action(tasks_actions::TryAgain { task });
        w.cx.run_until_parked();
        let chars = w.snaps().2.expect("the question").reason_chars;
        assert_eq!(chars, Some(why.len()));
        w.keys("y");
        assert_eq!(w.asked().why, [why]);
        assert_eq!(w.question(), None);
    }
}

/// `/invite` takes a reason as the other commands about people do: behind
/// them, or behind its flag, where it may start with anything.
#[gpui::test]
fn an_invitation_says_why(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    for (line, why) in [
        ("/invite @carol:example.org", None),
        (
            "/invite @carol:example.org for the plans",
            Some("for the plans"),
        ),
        (
            "/invite @carol:example.org -r \"@bob asked\"",
            Some("@bob asked"),
        ),
    ] {
        w.run(line);
        let batch = w.asked().acted.pop().expect(line);
        assert!(batch.act == Act::Invite, "{line}");
        assert_eq!(batch.reason.as_ref().map(Reason::text), why, "{line}");
    }
    w.run("/invite @carol:example.org @dave:example.org to plan");
    let asked = w.acting().expect("two are asked about");
    assert_eq!((asked.act, asked.reason_chars), ("invite", 7));
    w.keys("y");
    let batch = w.asked().acted.pop().expect("the user agreed");
    assert_eq!(batch.reason.as_ref().map(Reason::text), Some("to plan"));
}

/// `/msg` opens the chat with the message ready to send, behind what the
/// chat's draft holds, and asks before it starts one.
#[gpui::test]
fn a_message_is_carried_to_the_chat(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let chat = || {
        Ok(LinkTarget::Room {
            room: GARDEN,
            event: None,
        })
    };
    w.asked().opens = VecDeque::from([Ok(LinkTarget::AskChat { own: None }), chat()]);
    w.typed("/msg @carol:example.org are you there?");
    w.keys("enter");
    assert_eq!(w.asked().links.len(), 1);
    assert!(!w.asked().links[0].1, "no chat is started unasked");
    w.cx.dispatch_action(link::Confirm);
    w.cx.run_until_parked();
    assert!(w.asked().links[1].1);
    assert_eq!(w.text(), "are you there?");
    w.typed(" ");
    assert_eq!(w.text(), "are you there? ", "writing goes on in the chat");
    assert!(w.asked().sent.is_empty(), "the user sends it");

    w.asked().opens = VecDeque::from([chat()]);
    w.workspace.update_in(w.cx, |ws, window, cx| {
        ws.open_room(0, HOME, OpenKind::Target, window, cx);
    });
    w.write();
    w.typed("/dm @");
    w.keys("enter");
    w.typed("hello @carol");
    w.keys("enter enter");
    assert_eq!(w.text(), "are you there? \nhello @Carol ");
    w.keys("enter");
    let sent = w.asked().sent.pop().expect("a message");
    assert_eq!(sent.mentions[0].to, MentionTo::User(UserKey(1)));
}

/// A message carried to a chat where a message is edited goes to the draft
/// behind the edit, and never into the edit (B990).
#[gpui::test]
fn a_message_is_carried_behind_an_edit(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.workspace.update_in(w.cx, |ws, window, cx| {
        ws.open_room(0, GARDEN, OpenKind::Target, window, cx);
        let model = ws.accounts.first_mut().expect("one account");
        let values = std::iter::once(own(1)).collect();
        let batch = model.apply_timeline(GARDEN, vec![VectorDiff::Reset { values }], &[]);
        ws.timeline_batch(0, GARDEN, &batch, cx);
    });
    w.write();
    w.typed("draft");
    w.keys("escape up e");
    w.typed("!");
    let edited = w.text();
    let garden = w.focused();
    let editing = |w: &mut Window<'_>| {
        let workspace = &w.workspace;
        w.cx.update(|_, cx| workspace.read(cx).is_editing(garden.raw()))
    };
    assert!(editing(&mut w));

    w.workspace.update_in(w.cx, |ws, window, cx| {
        ws.open_room(0, HOME, OpenKind::Target, window, cx);
    });
    w.write();
    w.asked().opens = VecDeque::from([Ok(LinkTarget::Room {
        room: GARDEN,
        event: None,
    })]);
    w.typed("/msg @carol:example.org are you there?");
    w.keys("enter");
    assert_eq!(w.focused(), garden);
    assert!(editing(&mut w));
    assert_eq!(w.text(), edited, "the edit is as it was");
    w.keys("escape escape");
    assert!(!editing(&mut w));
    assert_eq!(w.text(), "draft\nare you there?");
}

/// The two actions: `/` in an empty composer opens the list, and a line is
/// run without touching the draft.
#[gpui::test]
fn a_command_is_started_and_run_by_an_action(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.cx.dispatch_action(composer::StartCommand);
    w.cx.run_until_parked();
    assert_eq!(w.text(), "/");
    assert!(w.offered().len() > 8);
    w.clear();
    w.typed("half a thought");
    w.cx.dispatch_action(composer::StartCommand);
    w.cx.run_until_parked();
    assert_eq!(w.text(), "half a thought");
    w.run("/me waves");
    assert_eq!(w.asked().sent[0].sent_as, SentAs::Emote);
    w.run("waves");
    w.run(" /me waves");
    w.run("/wave");
    assert_eq!(w.asked().sent.len(), 1, "only a command is run");
    w.run("/leave --dry-run");
    assert!(w.question().is_some());
    w.cx.dispatch_action(rooms::Cancel);
    w.cx.run_until_parked();
    assert_eq!(w.text(), "half a thought");
}

/// The pairs of a list, as room and person.
fn pairs(batch: &Batch) -> Vec<(u64, u64)> {
    batch.pairs.iter().map(|p| (p.room.0, p.user.0)).collect()
}

/// A command about one person goes to the moderation question, with its
/// reason, and nothing is done before the user agreed. The draft goes when
/// the question opens.
#[gpui::test]
fn a_person_is_removed_after_the_question(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/kick @carol:example.org -- -enough of this");
    w.keys("enter");
    let asked = w.acting().expect("the user is asked first");
    assert_eq!(
        (asked.act, asked.stage, asked.going),
        ("remove", "asked", 1)
    );
    assert_eq!(w.asked().acted.len(), 0);
    w.keys("y");
    {
        let asked = w.asked();
        let [batch] = asked.acted.as_slice() else {
            panic!("one act");
        };
        assert_eq!(pairs(batch), [(1, 1)]);
        assert_eq!(
            batch.reason.as_ref().map(Reason::text),
            Some("-enough of this")
        );
        assert!(!batch.pattern && !batch.yes);
    }
    assert!(w.acting().is_none());
    w.write();
    assert_eq!(w.text(), "");
}

/// A pattern stands for the members it matches whom there is something to do
/// to: not the account itself, nor whoever is banned already.
#[gpui::test]
fn a_pattern_lists_whom_it_matches(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/ban -r spam @*:spam.example");
    w.keys("enter");
    let asked = w.acting().expect("a pattern always asks");
    let listed: Vec<u64> = asked.listed.iter().map(|(_, user, _)| *user).collect();
    assert_eq!(listed, [5, 6]);
    assert_eq!(w.asked().read, [HOME]);
    assert_eq!(w.asked().acted.len(), 0);
    w.keys("y");
    let batch = w.asked().acted.pop().expect("the user agreed");
    assert_eq!(batch.reason.as_ref().map(Reason::text), Some("spam"));
    assert!(batch.pattern);

    w.write();
    w.typed("/unban @*:spam.example");
    w.keys("enter");
    let asked = w.acting().expect("a pattern always asks");
    let listed: Vec<u64> = asked.listed.iter().map(|(_, user, _)| *user).collect();
    assert_eq!(listed, [7], "only who is banned");
    w.keys("n");

    // One that matches nobody is told, and can be put right.
    w.write();
    let typed = "/kick @*:other.example";
    w.typed(typed);
    w.keys("enter");
    assert_eq!(
        w.said().as_deref(),
        Some("Refused: /kick: that pattern matches nobody it could be done to")
    );
    assert_eq!(w.text(), typed);
    assert!(w.acting().is_none());
}

/// `*` is everybody there is something to do to, and `--yes` answers for a
/// pattern as well (D466). Roles take patterns too.
#[gpui::test]
fn everybody_is_acted_on_without_a_question(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/kick * -y raid");
    w.keys("enter");
    assert!(w.acting().is_none(), "--yes answered");
    let batch = w.asked().acted.pop().expect("nobody was asked");
    let people: Vec<u64> = pairs(&batch).iter().map(|(_, user)| *user).collect();
    assert_eq!(people, [1, 5, 6], "not the account, nor who is gone");
    assert_eq!(batch.reason.as_ref().map(Reason::text), Some("raid"));

    w.write();
    w.typed("/kick *");
    w.keys("enter");
    let asked = w.acting().expect("without it the user is asked");
    assert_eq!((asked.stage, asked.going), ("asked", 3));
    w.keys("n");

    w.write();
    w.typed("/op @*:spam.example --level 10 -y");
    w.keys("enter");
    let batch = w.asked().acted.pop().expect("a role by a pattern");
    assert_eq!(batch.act, Act::SetLevel(10));

    // Only a member can be matched, so an invitation takes no pattern.
    w.write();
    w.typed("/invite *");
    w.keys("enter");
    assert_eq!(
        w.said().as_deref(),
        Some("Refused: /invite: this command takes no pattern")
    );
}

/// `--in` acts in the rooms it names and not here, and a space stands for
/// itself and its rooms.
#[gpui::test]
fn people_are_acted_on_in_several_rooms(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let both = "/ban --yes @carol:example.org @dave:example.org @carol:example.org";
    w.typed(&format!(
        "{both} --in #garden:example.org -i #shed:example.org"
    ));
    w.keys("enter");
    let batch = w.asked().acted.pop().expect("each was named, with --yes");
    assert_eq!(pairs(&batch), [(2, 1), (2, 2), (3, 1), (3, 2)]);
    assert!(batch.yes && !batch.pattern);
    assert_eq!(w.said().as_deref(), Some("Banned 2 people in 2 rooms"));

    w.workspace.update(w.cx, |ws, cx| {
        let children = vec![(SPACE, vec![GARDEN, SHED])];
        ws.account_event(0, AccountEvent::SpaceChildren(children), cx);
    });
    w.write();
    w.typed("/ban -y @carol:example.org --in #space:example.org");
    w.keys("enter");
    assert!(w.acting().is_none(), "--yes answers for a space too");
    let batch = w.asked().acted.pop().expect("nobody was asked");
    let rooms: Vec<u64> = batch.pairs.iter().map(|pair| pair.room.0).collect();
    assert_eq!(rooms, [4, 2, 3]);

    w.write();
    w.typed("/ban @carol:example.org --in #space:example.org");
    w.keys("enter");
    let asked = w.acting().expect("a space asks");
    let rooms: Vec<u64> = asked.listed.iter().map(|(room, ..)| *room).collect();
    assert_eq!(rooms, [4, 2, 3]);
    assert_eq!(w.asked().acted.len(), 0);
    w.keys("escape");

    w.write();
    let typed = "/ban @carol:example.org -i #far:example.org";
    w.typed(typed);
    w.keys("enter");
    assert_eq!(
        w.said().as_deref(),
        Some("Refused: /ban: this account is in no room of one of those addresses")
    );
    assert_eq!(w.text(), typed);
}

/// `--dry-run` says what would happen, and agreeing to it does nothing.
#[gpui::test]
fn a_dry_run_acts_on_nobody(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/ban -ny @carol:example.org");
    w.keys("enter");
    let asked = w.acting().expect("the list is shown");
    assert!(asked.dry_run);
    assert_eq!((asked.stage, asked.going), ("asked", 1));
    w.keys("y");
    assert!(w.acting().is_none());
    assert_eq!(w.asked().planned.len(), 1);
    assert_eq!(w.asked().acted.len(), 0);
    assert_eq!(w.text(), "/ban -ny @carol:example.org");
}

/// `/op` gives a role by its name or a number, and `/deop` what everyone
/// has.
#[gpui::test]
fn a_role_is_given_and_taken(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    for (typed, level) in [
        ("/op @carol:example.org", 50),
        ("/op --level admin @carol:example.org", 100),
        ("/op -l75 @carol:example.org", 75),
        ("/deop @carol:example.org", 0),
    ] {
        w.write();
        w.typed(typed);
        w.keys("enter");
        let batch = w.asked().acted.pop().expect(typed);
        assert!(batch.act == Act::SetLevel(level), "{typed}");
    }
    w.write();
    w.typed("/op --level ");
    w.keys("tab");
    assert_eq!(w.offered().len(), 2);
    w.typed("lots @carol:example.org");
    w.keys("enter");
    assert_eq!(
        w.said().as_deref(),
        Some("Refused: /op: --level is admin, moderator or a number")
    );
    assert_eq!(w.asked().acted.len(), 0);
}

/// The menu offers the banned to `/unban`, and a space to `--in` alone.
#[gpui::test]
fn the_menu_offers_whom_a_command_is_for(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/unban @");
    assert_eq!(w.offered(), ["Mallory"]);
    w.keys("enter enter");
    let batch = w.asked().acted.pop().expect("one ban lifted");
    assert_eq!(pairs(&batch), [(1, 7)]);
    w.write();
    w.typed("/ban @");
    assert_eq!(w.offered(), ["Carol"]);
}

/// A room that is taken off the question is left alone, whatever the command.
/// Asked again about what a task left, the user has the last word: what they
/// take off goes from the background tasks, too.
#[gpui::test]
fn a_room_left_out_is_left_alone(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let joined = |room| Ok(LinkTarget::Room { room, event: None });
    w.asked().opens = VecDeque::from([joined(GARDEN)]);
    w.typed("/join #a:example.org #b:example.org");
    w.keys("enter");
    w.keys("j x y");
    let links: Vec<_> = w.asked().links.iter().map(|(l, _)| l.clone()).collect();
    assert!(
        matches!(links.as_slice(), [one] if one.contains("a:example.org")),
        "{links:?}"
    );

    w.asked().changed.clear();
    w.write();
    w.run("/roomname -i #garden:example.org -i #home:example.org Plot 7");
    w.keys("x y");
    let made: Vec<_> = w.asked().changed.iter().filter(|c| c.2).cloned().collect();
    assert_eq!(made, [(HOME, RoomEdit::Name("Plot 7".to_owned()), true)]);

    let refused = || Err(MembershipError::NotAllowed);
    w.asked().left = VecDeque::from([refused(), refused()]);
    w.write();
    w.run("/leave -r bye #garden:example.org #shed:example.org");
    w.keys("y");
    w.keys("escape");
    let again = |w: &mut Window<'_>| {
        w.workspace.read_with(w.cx, |ws, _| {
            let tasks = ws.tasks_snap().tasks;
            let left = tasks.iter().find(|t| t.offers.contains(&"try_again"));
            left.map(|task| task.id)
        })
    };
    let task = again(&mut w);
    assert!(task.is_some());
    w.asked().why.clear();
    w.cx.dispatch_action(tasks_actions::TryAgain { task });
    w.cx.run_until_parked();
    w.keys("x y");
    assert_eq!(w.asked().why.len(), 1, "one of the two");
    assert_eq!(again(&mut w), None);
}

/// One room's topic is changed at once; several are listed first, with whom
/// it cannot be done for, and only the others are changed.
#[gpui::test]
fn rooms_are_changed(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/topic Tools & seeds");
    w.keys("enter");
    let topic = |text: &str| RoomEdit::Topic(text.to_owned());
    assert_eq!(w.asked().changed, [(HOME, topic("Tools & seeds"), true)]);
    assert_eq!(w.said().as_deref(), Some("Changed the topic"));
    assert_eq!(w.text(), "");

    w.asked().changed.clear();
    w.typed("/roomname -i #garden:example.org -i #shed:example.org Plot 7");
    w.keys("enter");
    assert_eq!(w.question(), Some(("asked", vec!["listed", "failed"])));
    assert!(w.asked().changed.iter().all(|(.., made)| !made));
    w.keys("y");
    let made: Vec<_> = w.asked().changed.iter().filter(|c| c.2).cloned().collect();
    assert_eq!(made, [(GARDEN, RoomEdit::Name("Plot 7".to_owned()), true)]);
    assert_eq!(w.said().as_deref(), Some("Renamed 1 room"));

    w.asked().changed.clear();
    w.write();
    for (typed, said) in [
        (
            "/topic",
            "Refused: /topic: it has no text; --clear takes the old one away",
        ),
        (
            "/topic --clear now",
            "Refused: /topic: --clear takes no text",
        ),
        (
            "/topic -i #shed:example.org Tools",
            "/topic: it takes power level 50",
        ),
    ] {
        w.typed(typed);
        w.keys("escape");
        w.write();
        w.keys("enter");
        assert_eq!(w.said().as_deref(), Some(said));
        assert_eq!(w.text(), typed);
        w.clear();
    }
    w.asked().changed.clear();
    w.typed("/topic --clear");
    w.keys("enter");
    assert_eq!(w.asked().changed, [(HOME, topic(""), true)]);
}

/// `/resendstate` is for the room it is typed in. It leaves the composer once
/// that was done, and stays where nothing could be sent (D1094).
#[gpui::test]
fn the_encrypted_name_is_sent_again(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/resendstate");
    w.keys("escape");
    w.write();
    w.keys("enter");
    assert_eq!(w.asked().resent, [HOME]);
    assert!(
        w.said()
            .is_some_and(|said| said.contains("Sent 2 settings"))
    );
    assert_eq!(w.text(), "");
}

const WENT_ON: &str = "you went on to something else before it was ready; run it again";

/// A question that comes late never takes the keys from somebody who writes
/// on: a `y` of theirs would answer it.
#[gpui::test]
fn a_late_question_leaves_the_keys(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.wait();
    w.typed("/ban @*:spam.example");
    w.keys("enter");
    w.typed(" yes");
    w.answer();
    assert!(w.acting().is_none());
    assert_eq!(w.said(), Some(format!("Refused: /ban: {WENT_ON}")));
    w.typed("y");
    assert_eq!(w.text(), "/ban @*:spam.example yesy");
    w.clear();

    // The core's own question about one person comes later still.
    w.wait();
    w.typed("/ban @carol:example.org");
    w.keys("enter");
    w.answer_and_wait();
    assert_eq!(w.text(), "", "the ban is under way");
    w.typed("yes");
    w.answer();
    assert!(w.acting().is_some());
    assert_eq!(
        w.said().as_deref(),
        Some("The command has a question for you")
    );
    w.typed(" y");
    assert_eq!(w.text(), "yes y");
    assert_eq!(w.asked().acted.len(), 0);
    // The keys go there when the user has them go.
    w.keys("escape y");
    assert_eq!(w.asked().acted.len(), 1);
    assert!(w.acting().is_none());
    w.typed("!");
    assert_eq!(w.text(), "yes y!", "writing goes on");
    w.clear();

    // A chat, whose question `enter` agrees to, and a room that opens.
    w.asked().opens = VecDeque::from([Ok(LinkTarget::AskChat { own: None })]);
    w.wait();
    w.typed("/msg @carol:example.org hello");
    w.keys("enter");
    w.typed("!");
    w.answer();
    assert!(!w.link_asked());
    assert_eq!(w.said(), Some(format!("Refused: /msg: {WENT_ON}")));
    w.clear();
    let garden = LinkTarget::Room {
        room: GARDEN,
        event: None,
    };
    w.asked().opens = VecDeque::from([Ok(garden)]);
    w.wait();
    w.typed("/join #a:example.org");
    w.keys("enter");
    w.keys("secondary-a backspace");
    w.typed("so");
    w.answer();
    assert_eq!(w.room(), Some(HOME));
    assert_eq!(w.said().as_deref(), Some("Joined the room"));
    w.typed("on");
    assert_eq!(w.text(), "soon");
}

/// A panel asks one question at a time, whichever command it is of.
#[gpui::test]
fn one_question_waits_at_a_time(cx: &mut TestAppContext) {
    const WAITS: &str = "Refused: a question waits for an answer in this panel";
    let mut w = Window::new(cx);
    w.run("/leave");
    assert!(w.question().is_some());
    w.run("/ban @*:spam.example");
    assert_eq!(w.said().as_deref(), Some(WAITS));
    assert!(w.acting().is_none());
    w.keys("escape");
    assert!(w.question().is_none());

    w.run("/ban @*:spam.example");
    assert!(w.acting().is_some());
    for line in ["/leave", "/msg @carol:example.org", "/topic Tools"] {
        w.run(line);
        assert_eq!(w.said().as_deref(), Some(WAITS));
    }
    assert!(w.question().is_none());
    assert_eq!(w.asked().changed.len(), 0);
    w.keys("escape");
    assert!(w.acting().is_none());

    // The first is still being read when the second asks.
    w.wait();
    w.run("/ban @*:spam.example");
    w.run("/leave");
    w.answer();
    assert_eq!(w.said(), Some(format!("Refused: /ban: {WENT_ON}")));
    assert!(w.acting().is_none());
    assert_eq!(w.question(), Some(("asked", vec!["warned"])));
}

/// A command leaves the composer once it was carried out, and stays there
/// when it was not.
#[gpui::test]
fn a_command_that_fails_stays_in_the_composer(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let join = "/join #a:example.org";
    w.asked().opens = VecDeque::from([Err(LinkError::JoinFailed)]);
    w.typed(join);
    w.keys("enter");
    assert_eq!(w.text(), join);
    w.clear();

    let message = "/msg @carol:example.org are you there?";
    let ask = || Ok(LinkTarget::AskChat { own: None });
    let fails = || Err(LinkError::JoinFailed);
    w.asked().opens = VecDeque::from([fails(), ask(), ask(), fails()]);
    w.typed(message);
    w.keys("enter");
    assert_eq!(w.text(), message, "it could not be looked for");
    w.keys("enter");
    assert!(w.link_asked());
    assert_eq!(w.text(), message, "the user is asked");
    w.keys("escape");
    assert!(!w.link_asked());
    w.typed(" ");
    assert_eq!(w.text(), format!("{message} "), "and declined");
    w.keys("enter");
    assert!(w.link_asked());
    w.keys("enter");
    assert_eq!(w.asked().links.len(), 5);
    assert!(w.asked().links.last().is_some_and(|(_, agreed)| *agreed));
    assert_eq!(w.text(), format!("{message} "), "the chat did not start");
}

/// The room a command was typed in is left last, since its panel, and the
/// question there, close with it.
#[gpui::test]
fn the_room_of_the_question_is_left_last(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/leave #home:example.org #garden:example.org #shed:example.org");
    w.keys("enter");
    w.keys("y");
    let agreed: Vec<RoomKey> = w
        .asked()
        .leaves
        .iter()
        .filter(|(_, agreed)| *agreed)
        .map(|(room, _)| *room)
        .collect();
    assert_eq!(agreed, [GARDEN, SHED, HOME]);
    assert_eq!(w.said().as_deref(), Some("Left 3 rooms"));
}

/// The end of a run gives the keys to the composer only where its question
/// had them.
#[gpui::test]
fn the_end_of_a_run_leaves_the_palette_open(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/leave #garden:example.org #shed:example.org");
    w.keys("enter");
    w.wait();
    w.keys("y");
    w.cx.dispatch_action(crate::actions::palette::Open);
    w.cx.run_until_parked();
    w.answer();
    w.typed("sett");
    assert_eq!(w.text(), "", "the palette has the keys");
    w.keys("escape");
    assert_eq!(w.question(), None);
}

/// A command on rooms that is paused asks for the next one only once the
/// user goes on, and its panel is free meanwhile.
#[gpui::test]
fn a_paused_command_asks_for_no_other_room(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/leave #garden:example.org #shed:example.org");
    w.keys("enter");
    w.wait();
    w.keys("y");
    w.keys("p b");
    assert_eq!(w.question(), None);
    let left = |w: &Window<'_>| w.asked().leaves.iter().filter(|(_, sent)| *sent).count();
    w.answer();
    assert_eq!(left(&w), 1, "what was under way is answered");
    let state = |w: &mut Window<'_>| {
        let snap = w.workspace.read_with(w.cx, |ws, _| ws.tasks_snap());
        let task = snap.tasks.first().expect("it is listed");
        (task.state, task.done)
    };
    assert_eq!(state(&mut w), ("paused", 1));
    w.cx.dispatch_action(tasks_actions::TogglePauseAll);
    w.cx.run_until_parked();
    assert_eq!(left(&w), 2);
    assert_eq!(state(&mut w), ("done", 2));
}

/// A flag behind the text is a mistake, not a part of a room's topic.
#[gpui::test]
fn a_flag_behind_a_topic_is_refused(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let typed = "/topic Tools --in #garden:example.org";
    w.typed(typed);
    w.keys("escape");
    w.write();
    w.keys("enter");
    assert_eq!(
        w.said().as_deref(),
        Some(
            "Refused: /topic: the topic holds something that looks like a flag; put flags \
             first, or -- before the topic"
        )
    );
    assert_eq!(w.text(), typed);
    assert_eq!(w.asked().changed.len(), 0);
    w.clear();
    w.typed("/topic -- Tools --in the shed");
    w.keys("enter");
    let topic = RoomEdit::Topic("Tools --in the shed".to_owned());
    assert_eq!(w.asked().changed, [(HOME, topic, true)]);
}

/// A command behind a space goes to other rooms as little as to this one.
#[gpui::test]
fn a_command_behind_a_space_is_not_broadcast(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed(" /leave #garden:example.org");
    w.keys("escape");
    let panel = w.focused().raw();
    let asked = Broadcast {
        text: None,
        to: None,
    };
    let said = w.workspace.update_in(w.cx, |ws, window, cx| {
        ws.open_broadcast(panel, asked, window, cx)
    });
    said.expect("the panel is there");
    assert_eq!(
        w.said().as_deref(),
        Some(
            "Refused: a space stands before /leave. Take it out to run the command, or start \
             with // to send the text"
        )
    );
    let workspace = &w.workspace;
    let open = w.cx.update(|_, cx| {
        workspace
            .read(cx)
            .snapshot(cx)
            .broadcast
            .and_then(|b| b.flow)
            .is_some()
    });
    assert!(!open);
}

/// A name nobody has may be somebody's address, which no label or snapshot
/// repeats.
#[gpui::test]
fn a_name_that_may_be_an_address_is_not_repeated(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/@carol:example.org hello");
    let said = "there is no such command. Start with // to send a message that begins with a \
                slash";
    assert_eq!(w.hint().problem.as_deref(), Some(said));
    w.keys("enter");
    assert_eq!(w.said(), Some(format!("Refused: {said}")));
    assert_eq!(w.text(), "/@carol:example.org hello");
}

/// A sum's answers stand in the menu while it is typed. `enter` puts one in
/// the composer in the command's place and sends nothing; the next one sends
/// it as any message (D464).
#[gpui::test]
fn an_answer_takes_the_place_of_its_sum(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/calculate 2*3");
    assert_eq!(w.offered(), ["2×3 = 6", "6, Only the answer"]);
    // Wherever the caret is, the answer is that of the whole.
    w.keys("left left");
    assert_eq!(w.offered(), ["2×3 = 6", "6, Only the answer"]);
    w.typed("1");
    assert_eq!(w.offered()[0], "21×3 = 63");
    w.keys("down enter");
    assert_eq!(w.text(), "63");
    assert_eq!(w.asked().sent, []);
    w.keys("enter");
    assert_eq!(w.asked().sent, [DraftText::from("63")]);
    assert_eq!(w.text(), "");

    w.typed("/convert 5 ft");
    assert_eq!(
        w.offered(),
        ["5 ft = 1.524 m", "5 ft = 152.4 cm", "5 ft = 60 inches"]
    );
    w.typed(" to cm");
    w.keys("tab");
    assert_eq!(w.text(), "5 ft = 152.4 cm");
    // One undo brings the command back.
    w.keys("secondary-z");
    assert_eq!(w.text(), "/convert 5 ft to cm");
}

/// A click takes an answer, as `enter` does.
#[gpui::test]
fn an_answer_is_taken_by_a_click(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/calc 2+2");
    let panel = w.focused().raw();
    let entry: &'static str = Box::leak(format!("completion-{panel}-1").into_boxed_str());
    let entry = w.cx.debug_bounds(entry).expect("the second answer");
    w.cx.simulate_click(entry.center(), gpui::Modifiers::none());
    w.cx.run_until_parked();
    assert_eq!(w.text(), "4");
    assert_eq!(w.asked().sent, []);
}

/// `enter` finds the answer where the menu was closed, and says what is
/// wrong with a sum that has none. What an action runs answers in an empty
/// composer, and never over a draft.
#[gpui::test]
fn a_sum_without_a_menu_is_answered_too(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/convert 5 in to cm");
    w.keys("escape");
    assert_eq!(w.offered(), [""; 0]);
    w.write();
    w.keys("enter");
    assert_eq!(w.text(), "5 in = 12.7 cm");
    w.clear();

    for (typed, why, early) in [
        (
            "/calc 1,5 + 1",
            "a comma only groups thousands, as in 1,234. Write decimals with a point",
            true,
        ),
        ("/calc 5 +", "it cannot be read as a sum", false),
        (
            "/convert 5 kg to m",
            "these units do not measure the same thing",
            false,
        ),
    ] {
        w.typed(typed);
        assert!(w.offered().is_empty(), "{typed}");
        assert_eq!(w.hint().problem.as_deref(), early.then_some(why), "{typed}");
        w.keys("enter");
        let name = typed.split(' ').next().expect("a name");
        assert_eq!(w.said(), Some(format!("Refused: {name}: {why}")));
        assert_eq!(w.text(), typed);
        w.clear();
    }

    w.run("/calculate 7*6");
    assert_eq!(w.text(), "7×6 = 42");
    w.run("/calculate 1+1");
    assert_eq!(w.text(), "7×6 = 42");
    assert_eq!(
        w.said().as_deref(),
        Some("Refused: the answer goes in the composer, which holds a draft")
    );
    assert_eq!(w.asked().sent, []);
}

/// A word that nothing completes changes nothing from frame to frame, so
/// that whoever waits for the window to be idle is answered.
#[gpui::test]
fn a_word_nothing_completes_leaves_the_window_idle(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    for typed in [
        "/xyzzy",
        "/topic",
        "/ban @*:spam.example",
        "@nobody",
        "/calculate 5 +",
        "/convert 5 ft",
    ] {
        w.typed(typed);
        let workspace = &w.workspace;
        let mut drawn = || {
            w.cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
                workspace.read(cx).busy_and_data_revision()
            })
        };
        let first = drawn();
        assert_eq!(drawn(), first, "{typed}");
        w.clear();
    }
}
