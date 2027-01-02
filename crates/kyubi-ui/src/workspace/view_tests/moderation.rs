// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the question before people are acted on (`acting.rs`) and
//! of the Manage view (`manage.rs`), with a fake account that answers as the
//! actor does: a dry run first, which sends nothing, and the act or the edit
//! only once the user agreed to what was asked.

mod addresses;
mod history;
mod upgrade;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::addresses::Stands;
use kyubi_core::attachment::Unstrippable;
use kyubi_core::layout::OpenKind;
use kyubi_core::membership::JoinRule;
use kyubi_core::moderation::{self, Act, ActQuestion, History, Own, Refusal, RoomNow, Warning};
use kyubi_core::moderation_log;
use kyubi_core::room_tree::SpaceChildren;
use kyubi_core::room_upgrade;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::attachments::PictureError;
use kyubi_matrix::account::links::LinkCommand;
use kyubi_matrix::account::members::{
    Member, MembersCommand, MembersEvent, Membership, Power, Rest, Role,
};
use kyubi_matrix::account::moderation::{
    Answer, Batch, Failure, ModerationCommand, ModerationEvent, Pair, Stop,
};
use kyubi_matrix::account::moderation_log::Done;
use kyubi_matrix::account::read_only::HeldBack;
use kyubi_matrix::account::resend_state::Resent;
use kyubi_matrix::account::room_addresses::{AddressRefusal, Addresses};
use kyubi_matrix::account::room_admin::{
    EditAnswer, LevelName, Levels, MemberServer, Question, RoomAdmin, RoomChange, RoomEdit,
    RoomEvent, Servers,
};
use kyubi_matrix::account::room_picture::NewPicture;
use kyubi_matrix::account::room_upgrade::{Linked, Look, Upgrade, UpgradeAnswer, VersionLine};
use kyubi_matrix::account::rows::{RoomKey, UserKey};
use kyubi_matrix::account::topic::Topic;
use kyubi_matrix::reason::Reason;
use kyubi_matrix::storage::AcctId;
use tokio::sync::mpsc::UnboundedSender;

use super::super::acting::{Target, Wanted};
use super::super::context_menu_tests::{click, drawn, right_click};
use super::super::create_join_tests::with_labs;
use super::super::manage::{Line, actions as manage};
use super::super::members::actions as members;
use super::super::one_place_tests::only_when_asked;
use super::super::{PanelKind, Workspace};
use super::navigator::entry;
use super::{workspace, workspace_of};
use crate::snapshot::{ManageLineSnap, ModelSnap};
use crate::workspace::ActingSnap;

/// The address the fake account asks about before it is freed, and the one
/// that leads to another room.
const FREED: &str = "#old:home.example.org";
const TAKEN: &str = "#taken:home.example.org";

/// What the fake account heard.
#[derive(Default)]
pub(super) struct Heard {
    /// Rooms followed and no longer followed.
    followed: Vec<String>,
    /// The acts the user agreed to.
    acted: Vec<Batch>,
    /// The rooms whose member lists are read again.
    reread: Vec<u64>,
    /// Edits asked about, and edits to be made.
    checked: Vec<Vec<RoomChange>>,
    edited: Vec<Vec<RoomChange>>,
    /// The rooms whose encrypted state is sent again.
    resent: Vec<u64>,
    /// Whether nothing is answered: what came is kept in `held`.
    hold: bool,
    held: Vec<(Stop, Channel)>,
    /// Whether a member's changed identity holds back what is encrypted.
    identity: bool,
    /// What an upgrade is found to mean, or nothing where it can't be read.
    look: Option<fn() -> Look>,
    looked: usize,
    /// The upgrades the user agreed to.
    upgraded: Vec<Upgrade>,
    /// Whether the room is found changed the next time it is to be upgraded.
    changed: bool,
    /// The links opened, and whether the user was asked first.
    opened: Vec<(String, bool)>,
    /// What each step of reading what moderators did finds, in order.
    steps: Vec<Found>,
    /// What was shown and how many entries there were when a step was asked
    /// for.
    read: Vec<(moderation_log::Choice, usize)>,
}

/// What one step of reading what moderators did finds: the events, and
/// whether there is more.
type Found = Result<(Vec<Done>, bool), Failure>;

/// What an answer that was held back would go through.
type Channel = Box<dyn std::any::Any + Send>;

/// An account in which person 2 has as much power as the account, and no
/// act on person 4 comes through.
struct Moderating {
    acct: AcctId,
    heard: Arc<Mutex<Heard>>,
}

impl AccountHandle for Moderating {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let Ok(mut heard) = self.heard.lock() else {
            return Err(ActorGone);
        };
        let command = match command {
            Command::Moderation(command) => command,
            Command::Members(MembersCommand::Refresh { room }) => {
                heard.reread.push(room.0);
                return Ok(());
            }
            Command::Links(LinkCommand::Open {
                href, confirmed, ..
            }) => {
                heard.opened.push((href, confirmed));
                return Ok(());
            }
            Command::Links(LinkCommand::Person { href, done }) => {
                heard.opened.push((href, false));
                let _sent = done.send(Ok(UserKey(3)));
                return Ok(());
            }
            _ => return Ok(()),
        };
        if heard.hold {
            match command {
                ModerationCommand::Plan { stop, answers, .. }
                | ModerationCommand::Act { stop, answers, .. } => {
                    heard.held.push((stop, Box::new(answers)));
                    return Ok(());
                }
                ModerationCommand::Edit { stop, answers, .. } => {
                    heard.held.push((stop, Box::new(answers)));
                    return Ok(());
                }
                ModerationCommand::ReadHistory { stop, done, .. } => {
                    heard.held.push((stop, Box::new(done)));
                    return Ok(());
                }
                ModerationCommand::LookUpgrade { stop, done, .. } => {
                    heard.held.push((stop, Box::new(done)));
                    return Ok(());
                }
                ModerationCommand::Upgrade { stop, answers, .. } => {
                    heard.held.push((stop, Box::new(answers)));
                    return Ok(());
                }
                _ => {}
            }
        }
        match command {
            ModerationCommand::Plan { batch, answers, .. } => {
                for (at, pair) in batch.pairs.iter().enumerate() {
                    let _sent = answers.send((at, judged(batch.act, pair)));
                }
            }
            ModerationCommand::Act { batch, answers, .. } => {
                for (at, pair) in batch.pairs.iter().enumerate() {
                    let answer = match judged(batch.act, pair) {
                        Answer::Ready if pair.user == UserKey(4) => {
                            Answer::Failed(Failure::Refused)
                        }
                        Answer::Ready if batch.act == Act::Invite && !batch.unshared => {
                            Answer::Failed(Failure::HistoryUnshared)
                        }
                        Answer::Ready => Answer::Done,
                        not_yet => not_yet,
                    };
                    let _sent = answers.send((at, answer));
                }
                let asks = |pair: &Pair| matches!(judged(batch.act, pair), Answer::Asks(_));
                if !batch.pairs.iter().all(asks) {
                    heard.acted.push(batch);
                }
            }
            ModerationCommand::Follow { room } => heard.followed.push(format!("follow {}", room.0)),
            ModerationCommand::Unfollow { room } => {
                heard.followed.push(format!("unfollow {}", room.0));
            }
            ModerationCommand::Edit {
                changes,
                dry,
                answers,
                ..
            } => {
                for (at, change) in changes.iter().enumerate() {
                    let held = heard.identity && change.edit == RoomEdit::EncryptState;
                    let answer = if held {
                        EditAnswer::Failed(Failure::HeldBack(HeldBack::IdentityBroken))
                    } else {
                        answer(change, dry)
                    };
                    let _sent = answers.send((at, answer));
                }
                if dry {
                    heard.checked.push(changes);
                } else {
                    heard.edited.push(changes);
                }
            }
            ModerationCommand::ResendState { room, done, .. } => {
                heard.resent.push(room.0);
                let _sent = done.send(Ok(Resent {
                    sent: 2,
                    ..Resent::default()
                }));
            }
            ModerationCommand::CleanPicture { bytes, done } => {
                let _sent = done.send(a_cleaned_picture(self.acct, bytes));
            }
            ModerationCommand::ReadHistory { mut log, done, .. } => {
                heard.read.push((log.choice(), log.entries().len()));
                let found = if heard.steps.is_empty() {
                    Ok((Vec::new(), false))
                } else {
                    heard.steps.remove(0)
                };
                let _sent = done.send(found.map(|(found, more)| {
                    let oldest = found.last().map(|done| done.time);
                    log.add(found);
                    log.reached(oldest.or(log.oldest()), more);
                    log
                }));
            }
            ModerationCommand::LookUpgrade { done, .. } => {
                heard.looked += 1;
                let look = heard.look.map(|look| Box::new(look()));
                let _sent = done.send(look.ok_or(Failure::Unreadable));
            }
            ModerationCommand::Upgrade {
                upgrade, answers, ..
            } => {
                for (at, answer) in upgraded(&upgrade, std::mem::take(&mut heard.changed)) {
                    let _sent = answers.send((at, answer));
                }
                heard.upgraded.push(upgrade);
            }
            ModerationCommand::Own { .. }
            | ModerationCommand::FindArrivals { .. }
            | ModerationCommand::FindMessages { .. }
            | ModerationCommand::DeleteMessages { .. }
            | ModerationCommand::Person { .. }
            | ModerationCommand::Rights { .. }
            | ModerationCommand::FollowSeveral { .. }
            | ModerationCommand::EditSeveral { .. } => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// What the actor answers to an upgrade, step by step: person 4 can't be
/// invited, and nothing is done where the room is found `changed`.
fn upgraded(upgrade: &Upgrade, changed: bool) -> Vec<(usize, UpgradeAnswer)> {
    if changed {
        return vec![(0, UpgradeAnswer::Changed)];
    }
    let new = upgrade.agreed.iter();
    let new = new.map(|_| UpgradeAnswer::Replaced(RoomKey(9)));
    let placed = upgrade.spaces.iter().map(|_| UpgradeAnswer::Placed);
    let invited = upgrade.people.iter().map(|user| {
        UpgradeAnswer::Invited(if *user == UserKey(4) {
            Answer::Failed(Failure::Refused)
        } else {
            Answer::Done
        })
    });
    new.chain(placed).chain(invited).enumerate().collect()
}

/// `bytes` as the account cleans them for a room's picture.
fn a_cleaned_picture(acct: AcctId, bytes: Vec<u8>) -> Result<NewPicture, PictureError> {
    let settings = kyubi_media::Settings {
        strip: true,
        original_quality: false,
        unstrippable: Unstrippable::Refuse,
        max_dimension: 1024,
        jpeg_quality: 85,
    };
    let item = kyubi_media::Prepared::new(bytes, &settings).ok();
    let item = item.filter(|item| item.dimensions().is_some());
    let item = item.ok_or(PictureError::NotAPicture)?;
    Ok(NewPicture::new(acct, item))
}

/// What the core says of an act on `pair`: everything but an invitation and
/// a lifted ban asks first.
fn judged(act: Act, pair: &Pair) -> Answer {
    if matches!(act, Act::Invite | Act::Unban) {
        return Answer::Ready;
    }
    if pair.user == UserKey(2) {
        return Answer::Refused(Refusal::Rank);
    }
    let question = ActQuestion {
        room: pair.room.0,
        user: pair.user.0,
        act,
        membership: Some(kyubi_core::room_list::Membership::Joined),
        lasting: None,
    };
    if pair.agreed == Some(question) {
        Answer::Ready
    } else {
        Answer::Asks(question)
    }
}

/// What the actor answers to `change`: a public room and a server shut out
/// are asked about first, and so is encryption of the name, after which one
/// setting is left. A topic does not come through. Of the addresses one is
/// taken by another room, and to free one is asked about.
fn answer(change: &RoomChange, dry: bool) -> EditAnswer {
    let question = match &change.edit {
        RoomEdit::Join(JoinRule::Public, _) => Some(Question::Setting(Warning::AnyoneJoins)),
        RoomEdit::EncryptState => Some(Question::Setting(Warning::CannotUndo)),
        RoomEdit::Servers(edit) if !edit.deny_add.is_empty() => Some(Question::Servers {
            room: change.room,
            names: vec!["spam.example.org".to_owned()],
        }),
        RoomEdit::Addresses(edit) if edit.of(FREED) == Some(Stands::Gone) => {
            Some(Question::Addresses {
                room: change.room,
                names: vec![FREED.to_owned()],
            })
        }
        RoomEdit::Addresses(edit) if edit.of(TAKEN).is_some() => {
            return EditAnswer::Address(AddressRefusal::Taken(TAKEN.to_owned()));
        }
        _ => None,
    };
    match question {
        Some(question) if change.agreed.as_ref() != Some(&question) => EditAnswer::Asks(question),
        _ if dry => EditAnswer::Ready,
        _ if matches!(change.edit, RoomEdit::Topic(_)) => EditAnswer::Failed(Failure::NotAllowed),
        _ if change.edit == RoomEdit::EncryptState => EditAnswer::StateLeft(Ok(Resent {
            sent: 1,
            not_allowed: 1,
            ..Resent::default()
        })),
        _ => EditAnswer::Done,
    }
}

/// A workspace with room 1's timeline open through the fake account.
pub(super) fn open(
    cx: &mut TestAppContext,
) -> (Entity<Workspace>, Arc<Mutex<Heard>>, &mut VisualTestContext) {
    let heard = Arc::<Mutex<Heard>>::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Moderating {
        acct: AcctId::new_random(),
        heard: Arc::clone(&heard),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    (workspace, heard, cx)
}

fn hear<T>(heard: &Mutex<Heard>, f: impl FnOnce(&Heard) -> T) -> T {
    f(&heard.lock().expect("no thread panicked with it"))
}

pub(super) fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

/// Person `user`, with power level `level`.
pub(super) fn person(user: u64, level: i64) -> Member {
    Member {
        user: UserKey(user),
        display_name: Some(format!("Person {user}")),
        user_id: format!("@user{user}:example.org"),
        own: false,
        membership: Membership::Joined,
        power: Power::Level(level),
        listed: level > 0,
        role: if level > 0 {
            Role::Administrator
        } else {
            Role::User
        },
        reason: None,
        face: kyubi_matrix::account::avatars::Face::default(),
    }
}

/// Opens room 1's members view with four people in it.
fn open_members(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    cx.dispatch_action(members::OpenMembers);
    cx.run_until_parked();
    workspace.update(cx, |ws, cx| {
        let list = MembersEvent::List {
            room: RoomKey(1),
            outcome: Ok(vec![
                person(2, 100),
                person(3, 0),
                person(4, 0),
                person(5, 0),
            ]),
            rest: Rest::Nothing,
            rights: None,
        };
        ws.members_event(0, list, cx);
    });
    cx.run_until_parked();
}

pub(super) fn question(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Option<ActingSnap> {
    cx.update(|_, cx| workspace.read(cx).snapshot(cx).acting)
}

/// The people and the answers of the open question.
fn answers(question: &ActingSnap) -> Vec<(u64, Option<&'static str>)> {
    question
        .listed
        .iter()
        .map(|(_, user, answer)| (*user, *answer))
        .collect()
}

/// `x` ticks members and `shift-b` bans all of them in one question, which
/// says who cannot be banned. Nothing is sent until the user agrees; then
/// only those are who can be, with the reason typed, and whoever it did not
/// work for stays listed to try again.
#[gpui::test]
fn several_people_are_banned_in_one_question(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    open_members(&workspace, cx);
    cx.dispatch_action(members::MarkAll);
    cx.run_until_parked();
    let marked = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(ModelSnap::Members { members, .. }) => members
                    .iter()
                    .filter(|m| m.marked)
                    .map(|m| m.user)
                    .collect(),
                _ => Vec::new(),
            }
        })
    };
    assert_eq!(marked(cx), [2, 3, 4, 5]);
    cx.dispatch_action(members::ClearMarks);
    // A click with `shift` ticks from the selection to there, either way, and
    // the next one draws the same range anew.
    cx.dispatch_action(members::Select { member: 4 });
    cx.dispatch_action(members::MarkTo { member: 5 });
    cx.run_until_parked();
    assert_eq!(marked(cx), [4, 5]);
    cx.dispatch_action(members::MarkTo { member: 2 });
    cx.run_until_parked();
    assert_eq!(marked(cx), [2, 3, 4]);
    cx.dispatch_action(members::MarkMember { member: 5 });
    press(cx, "shift-b");
    let asked = question(&workspace, cx).expect("the user is asked first");
    assert_eq!((asked.act, asked.stage, asked.going), ("ban", "asked", 3));
    assert_eq!(
        answers(&asked).first(),
        Some(&(2, Some(Answer::Refused(Refusal::Rank).name())))
    );
    assert!(hear(&heard, |h| h.acted.is_empty()), "nothing was sent yet");
    let reason = cx
        .update(|_, cx| workspace.read(cx).acting_reason())
        .expect("a ban takes a reason");
    cx.update(|window, cx| {
        reason.update(cx, |field, cx| field.set_value("spam", window, cx));
    });
    // A bare `enter` agrees to nothing.
    press(cx, "enter");
    assert!(hear(&heard, |h| h.acted.is_empty()));
    press(cx, "y");
    hear(&heard, |h| {
        let batch = h.acted.first().expect("the user agreed");
        assert_eq!(h.acted.len(), 1);
        assert!(matches!(batch.act, Act::Ban));
        assert_eq!(batch.reason.as_ref().map(Reason::text), Some("spam"));
        let people: Vec<u64> = batch.pairs.iter().map(|p| p.user.0).collect();
        assert_eq!(people, [3, 4, 5], "nobody the core refused");
        assert!(batch.pairs.iter().all(|p| p.agreed.is_some()));
    });
    let left = question(&workspace, cx).expect("one of them did not work");
    assert_eq!(left.stage, "finished");
    assert!(answers(&left).contains(&(4, Some(Answer::Failed(Failure::Refused).name()))));
    press(cx, "escape");
    assert!(question(&workspace, cx).is_none());
}

/// Once everyone who could be acted on is, the question closes: whom the
/// core refused was listed before the user agreed. The list on screen is
/// read again, since a sync leaves changes out where many come at once.
#[gpui::test]
fn a_question_closes_when_all_that_can_be_done_is(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    open_members(&workspace, cx);
    cx.dispatch_action(members::MarkMember { member: 2 });
    cx.dispatch_action(members::MarkMember { member: 3 });
    press(cx, "shift-x");
    let asked = question(&workspace, cx).expect("the user is asked first");
    assert_eq!((asked.listed.len(), asked.going), (2, 1));
    assert!(hear(&heard, |h| h.reread.is_empty()));
    press(cx, "y");
    assert!(question(&workspace, cx).is_none());
    assert_eq!(hear(&heard, |h| h.reread.clone()), [1]);
}

/// Closing the question sends nothing, and the keys go back to the members.
#[gpui::test]
fn a_question_closed_sends_nothing(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    open_members(&workspace, cx);
    press(cx, "j j");
    press(cx, "shift-x");
    let asked = question(&workspace, cx).expect("one removal is asked about too");
    assert_eq!((asked.act, asked.listed.len()), ("remove", 1));
    press(cx, "n");
    assert!(question(&workspace, cx).is_none());
    assert!(hear(&heard, |h| h.acted.is_empty()));
    press(cx, "shift-r");
    let asked = question(&workspace, cx).expect("the keys work in the members view again");
    assert_eq!(asked.act, "set_level");
}

/// A loaded layout numbers its panels afresh, so a question open before it
/// is gone, and is not drawn over the room that has its panel's number then.
#[gpui::test]
fn a_loaded_layout_closes_the_question(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    act_on(&workspace, cx, Act::Ban, &[3], false);
    let asked = question(&workspace, cx).expect("the ban is asked about");
    let layout = crate::actions::OpenLayout {
        name: Some("classic".to_owned()),
        place: None,
    };
    workspace.update_in(cx, |ws, window, cx| ws.open_layout(&layout, window, cx));
    cx.run_until_parked();
    let reused = cx.update(|_, cx| {
        let panels = workspace.read(cx).layout.panels();
        panels.into_iter().any(|p| p.raw() == asked.panel)
    });
    assert!(reused, "else its number alone would close it");
    assert!(question(&workspace, cx).is_none());
    press(cx, "y");
    assert!(hear(&heard, |h| h.acted.is_empty()));
}

/// Asks for `act` on `people` of room 1, as a command does.
fn act_on(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    act: Act,
    people: &[u64],
    yes: bool,
) {
    let target = |user: &u64| Target {
        room: RoomKey(1),
        user: UserKey(*user),
        name: None,
        id: None,
    };
    let wanted = Wanted {
        account: 0,
        act,
        targets: people.iter().map(target).collect(),
        reason: String::new(),
        answers: false,
        pattern: false,
        yes,
        choose: false,
        dry: false,
        delete: None,
        joined: None,
        typed: None,
    };
    workspace.update_in(cx, |ws, window, cx| ws.act_on_people(wanted, window, cx));
    cx.run_until_parked();
}

/// The members of room 1 by the keys `users`, handed to the workspace.
fn people(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, users: &[u64]) {
    let list = users.iter().map(|user| person(*user, 0)).collect();
    workspace.update(cx, |ws, cx| {
        let list = MembersEvent::List {
            room: RoomKey(1),
            outcome: Ok(list),
            rest: Rest::Nothing,
            rights: None,
        };
        ws.members_event(0, list, cx);
    });
    cx.run_until_parked();
}

/// Ticks whose people all left the list are not swapped for the selected
/// member: an act is refused, however often, until the user chooses again.
#[gpui::test]
fn marks_that_went_act_on_nobody(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    open_members(&workspace, cx);
    cx.dispatch_action(members::MarkMember { member: 3 });
    cx.dispatch_action(members::MarkMember { member: 4 });
    // The selection goes on to a fifth, whom nobody ticked.
    press(cx, "j j j j");
    people(&workspace, cx, &[2, 4, 5]);
    people(&workspace, cx, &[2, 5]);
    press(cx, "shift-b");
    assert!(question(&workspace, cx).is_none(), "nobody chose anyone");
    press(cx, "shift-b");
    assert!(question(&workspace, cx).is_none(), "nor by asking twice");
    press(cx, "k j shift-b");
    let asked = question(&workspace, cx).expect("whom the user has chosen since");
    assert_eq!(asked.listed.len(), 1);
    press(cx, "n");
    // One that is left is still whom the act is about.
    cx.dispatch_action(members::MarkMember { member: 2 });
    cx.dispatch_action(members::MarkMember { member: 5 });
    cx.run_until_parked();
    people(&workspace, cx, &[5]);
    press(cx, "shift-b");
    let asked = question(&workspace, cx).expect("one of the ticked is there");
    assert_eq!(answers(&asked).first().map(|(user, _)| *user), Some(5));
}

/// Several people acted on without a question are drawn all the same, to be
/// counted and stopped; one person is not, until something else is asked for
/// meanwhile.
#[gpui::test]
fn a_run_can_be_seen_and_stopped(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    let stopped = |heard: &Mutex<Heard>| {
        hear(heard, |h| {
            h.held
                .iter()
                .map(|(stop, _)| stop.asked())
                .collect::<Vec<_>>()
        })
    };
    heard.lock().expect("nobody panicked").hold = true;
    act_on(&workspace, cx, Act::Unban, &[3, 4], true);
    let run = question(&workspace, cx).expect("two are drawn");
    assert_eq!((run.stage, run.listed.len()), ("acting", 2));
    press(cx, "escape");
    assert_eq!(stopped(&heard), [true]);
    // The answers end: whoever none came for is not known about.
    heard.lock().expect("nobody panicked").held.clear();
    cx.run_until_parked();
    assert_eq!(question(&workspace, cx).map(|q| q.stage), Some("finished"));
    press(cx, "escape");

    act_on(&workspace, cx, Act::Unban, &[3], false);
    assert!(question(&workspace, cx).is_none(), "one needs no question");
    act_on(&workspace, cx, Act::Unban, &[4], false);
    assert_eq!(stopped(&heard), [false, false], "each goes on by itself");
}

/// A question closed, or asked again, while the account still looks has it
/// stop looking.
#[gpui::test]
fn a_look_nobody_waits_for_is_stopped(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    let stopped = |heard: &Mutex<Heard>| {
        hear(heard, |h| {
            h.held
                .iter()
                .map(|(stop, _)| stop.asked())
                .collect::<Vec<_>>()
        })
    };
    open_members(&workspace, cx);
    heard.lock().expect("nobody panicked").hold = true;
    act_on(&workspace, cx, Act::Ban, &[3, 4], false);
    act_on(&workspace, cx, Act::Remove, &[3, 4], false);
    assert_eq!(stopped(&heard), [true, false]);
    press(cx, "escape");
    assert_eq!(stopped(&heard), [true, true]);

    open_manage(&workspace, cx, 100);
    let at = managed(&workspace, cx).at("encrypt");
    select(cx, at);
    press(cx, "enter secondary-s");
    assert_eq!(managed(&workspace, cx).saving, Some("checking"));
    assert_eq!(stopped(&heard), [true, true, false]);
    press(cx, "escape");
    assert_eq!(managed(&workspace, cx).saving, None);
    assert_eq!(stopped(&heard), [true, true, true]);
}

/// An invitation that failed over the room's history (Q70) opens the
/// question, where `w` or its button sends it without.
#[gpui::test]
fn an_invitation_goes_without_the_history(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    act_on(&workspace, cx, Act::Invite, &[7], false);
    let failed = question(&workspace, cx).expect("there is something to choose");
    assert_eq!(failed.stage, "finished");
    let at = drawn(cx, "kyubi.panel.timeline.", ".acting.without_history");
    click(cx, at);
    let asked = question(&workspace, cx).expect("the user is told what it means");
    assert_eq!((asked.stage, asked.going), ("asked", 1));
    press(cx, "y");
    assert!(question(&workspace, cx).is_none());
    let sent = hear(&heard, |h| {
        h.acted.iter().map(|b| b.unshared).collect::<Vec<_>>()
    });
    assert_eq!(sent, [false, true]);
}

/// While what is typed is no power level nobody is given the one before it.
#[gpui::test]
fn a_text_that_is_no_level_gives_none(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    open_members(&workspace, cx);
    cx.dispatch_action(members::Select { member: 3 });
    cx.run_until_parked();
    press(cx, "shift-r tab");
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("5o");
    cx.run_until_parked();
    let asked = question(&workspace, cx).expect("a role is chosen in it");
    assert_eq!(asked.going, 0);
    press(cx, "secondary-enter");
    assert!(hear(&heard, |h| h.acted.is_empty()));
    press(cx, "secondary-a");
    cx.simulate_input("50");
    cx.run_until_parked();
    let asked = question(&workspace, cx).expect("it still stands there");
    assert_eq!((asked.level, asked.going), (Some(50), 1));
}

/// A member's menu says what role they have, at *Change role* where the
/// account may change it and as a line of its own where not; and the question
/// marks the role they have now among the choices, or says it beside them
/// where it is none of those (D443).
#[gpui::test]
fn the_role_somebody_has_is_said_where_it_is_changed(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    cx.dispatch_action(members::OpenMembers);
    cx.run_until_parked();
    let list = |cx: &mut VisualTestContext, rights| {
        let list = MembersEvent::List {
            room: RoomKey(1),
            outcome: Ok(vec![person(2, 50), person(3, 30)]),
            rest: Rest::Nothing,
            rights,
        };
        workspace.update(cx, |ws, cx| ws.members_event(0, list, cx));
        cx.run_until_parked();
    };
    let tree = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(|window, _| window.debug_a11y_tree_json())
            .expect("the tree is there")
    };
    // Without the room's levels no role can be told from another.
    list(cx, None);
    let at = drawn(cx, "kyubi.panel.", ".member.2");
    right_click(cx, at);
    let read = tree(cx);
    assert!(!read.contains("Role: ") && !read.contains("Change role"));
    press(cx, "escape");
    for (rights, said) in [
        (
            super::commands::ordinary(),
            "Role: Moderator, power level 50",
        ),
        (
            super::commands::rights(),
            "Change role (now: Moderator, power level 50)",
        ),
    ] {
        list(cx, Some(rights));
        let at = drawn(cx, "kyubi.panel.", ".member.2");
        right_click(cx, at);
        let read = tree(cx);
        assert!(read.contains(said), "{said}");
        assert_eq!(read.contains("Change role"), said.starts_with("Change"));
        press(cx, "escape");
    }
    press(cx, "shift-r");
    assert!(question(&workspace, cx).is_some());
    let read = tree(cx);
    assert!(read.contains("Moderator, power level 50, the role now"));
    assert!(!read.contains("Now: "));
    press(cx, "escape");

    cx.dispatch_action(members::Select { member: 3 });
    press(cx, "shift-r");
    let read = tree(cx);
    assert!(!read.contains("the role now"));
    assert!(read.contains("Now: Power level 30"));
}

/// The rooms of a space are taken in by one switch, and left out again.
#[gpui::test]
fn a_ban_from_a_space_takes_in_its_rooms(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    workspace.update(cx, |ws, _| {
        let model = ws.accounts.get_mut(0).expect("the test's account");
        model.rooms = [entry(1, "work", true), entry(2, "general", false)]
            .into_iter()
            .collect();
        model.space_children = vec![SpaceChildren {
            space: 1,
            children: vec![2],
        }];
    });
    act_on(&workspace, cx, Act::Ban, &[3], false);
    let rooms = |cx: &mut VisualTestContext| {
        let asked = question(&workspace, cx).expect("a ban is asked about");
        let rooms: Vec<u64> = asked.listed.iter().map(|(room, ..)| *room).collect();
        (asked.space_rooms, rooms)
    };
    assert_eq!(rooms(cx), (Some(false), vec![1]));
    press(cx, "s");
    assert_eq!(rooms(cx), (Some(true), vec![1, 2]));
    press(cx, "s");
    assert_eq!(rooms(cx), (Some(false), vec![1]));
}

/// What room 1 is set to: the account is an administrator with level
/// `own`, two servers have people there and one is shut out.
pub(super) fn room(own: i64) -> RoomAdmin {
    let server = |name: &str, members, own| MemberServer {
        name: name.to_owned(),
        members,
        creators: 0,
        admins: 0,
        moderators: 0,
        own,
    };
    RoomAdmin {
        space: false,
        name: Some("Garden".to_owned()),
        topic: Topic::plain("Plants"),
        picture: false,
        sealed: None,
        state_encrypted: false,
        now: RoomNow {
            encrypted: false,
            join: JoinRule::Invite,
            history: History::Shared,
            listed: false,
        },
        listed: Some(false),
        addresses: Ok(Addresses {
            server: "home.example.org".to_owned(),
            all: Vec::new(),
        }),
        version: VersionLine {
            version: Some("10".to_owned()),
            recommended: Some("12".to_owned()),
            line: if own < 100 {
                room_upgrade::Line::Nothing(room_upgrade::Why::Level(100))
            } else {
                room_upgrade::Line::Upgrade
            },
            linked: Linked::default(),
        },
        joins: vec![JoinRule::Invite, JoinRule::Knock, JoinRule::Public],
        let_in: Vec::new(),
        levels: Levels {
            users_default: 0,
            events_default: 0,
            state_default: 50,
            invite: 0,
            kick: 50,
            ban: 50,
            redact: 50,
            notify_room: 50,
            events: BTreeMap::from([("org.example.odd".to_owned(), 75)]),
        },
        own: Own {
            joined: true,
            power: moderation::Power::Level(own),
        },
        servers: Ok(Some(Servers {
            allow: vec!["*".to_owned()],
            deny: vec!["old.example.org".to_owned()],
            ip_literals: false,
        })),
        present: Ok(vec![
            server("home.example.org", 12, true),
            server("spam.example.org", 3, false),
        ]),
    }
}

/// What the tests read of a Manage view.
struct Managed {
    lines: Vec<ManageLineSnap>,
    selected: usize,
    changes: usize,
    saving: Option<&'static str>,
    questions: Vec<&'static str>,
    problems: usize,
}

impl Managed {
    fn line(&self, name: &str) -> &ManageLineSnap {
        self.lines
            .iter()
            .find(|l| l.line == name)
            .unwrap_or_else(|| panic!("no line {name} in {:?}", self.lines))
    }

    /// The place of the line `name`.
    fn at(&self, name: &str) -> usize {
        self.lines
            .iter()
            .position(|l| l.line == name)
            .unwrap_or_else(|| panic!("no line {name}"))
    }

    /// The first line whose name starts with `start`.
    fn first(&self, start: &str) -> usize {
        self.lines
            .iter()
            .position(|l| l.line.starts_with(start))
            .unwrap_or_else(|| panic!("no line {start}"))
    }
}

fn managed(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Managed {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Manage {
                lines,
                selected,
                changes,
                saving,
                questions,
                problems,
                ..
            }) => Managed {
                lines,
                selected,
                changes,
                saving,
                questions,
                problems,
            },
            _ => panic!("the Manage view has the focus"),
        }
    })
}

/// Hands the workspace what room 1 is set to, as the actor would.
fn deliver(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, admin: RoomAdmin) {
    workspace.update(cx, |ws, cx| {
        let event = RoomEvent {
            room: RoomKey(1),
            outcome: Ok(Box::new(admin)),
        };
        ws.manage_event(0, ModerationEvent::Room(event), cx);
    });
    cx.run_until_parked();
}

pub(super) fn open_manage(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, own: i64) {
    cx.dispatch_action(manage::Open);
    cx.run_until_parked();
    deliver(workspace, cx, room(own));
}

fn select(cx: &mut VisualTestContext, line: usize) {
    cx.dispatch_action(manage::Select { line });
    cx.run_until_parked();
}

/// The Manage view follows its room through the panel's account while it is
/// open, and shows every kind of setting.
#[gpui::test]
fn the_manage_view_follows_its_room(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    assert_eq!(hear(&heard, |h| h.followed.clone()), ["follow 1"]);
    let view = managed(&workspace, cx);
    assert_eq!(view.line("name").value, "6 chars");
    assert_eq!(view.line("join").value, "People who are invited");
    assert_eq!(view.line("level.ban").value, "50");
    assert_eq!(view.line("encrypt").value, "off");
    assert_eq!(view.changes, 0);
    assert!(view.lines.iter().all(|l| !l.locked && !l.changed));
    let said = format!("{:?}", view.lines);
    assert!(!said.contains("example"), "no server and no type: {said}");
    workspace.update_in(cx, |ws, window, cx| {
        let panel = ws.layout.focused_panel();
        assert!(matches!(
            ws.panel_kind(panel),
            PanelKind::Manage(0, RoomKey(1))
        ));
        ws.edit(window, cx, |l| l.close(panel));
    });
    cx.run_until_parked();
    assert_eq!(
        hear(&heard, |h| h.followed.clone()),
        ["follow 1", "unfollow 1"]
    );
}

/// Changes wait until they are saved together. What the core asks about is
/// asked once, and only the answer sends anything, with that question
/// agreed to. The room's own word then takes the changes' place.
#[gpui::test]
fn changes_are_saved_together_after_one_question(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    let at = managed(&workspace, cx).at("join");
    select(cx, at);
    press(cx, "l l");
    let at = managed(&workspace, cx).at("level.invite");
    select(cx, at);
    press(cx, "l");
    let view = managed(&workspace, cx);
    assert_eq!(view.line("join").value, "Anyone");
    assert_eq!(view.line("level.invite").value, "50");
    assert_eq!(view.changes, 2);
    assert!(
        hear(&heard, |h| h.checked.is_empty()),
        "nothing is asked yet"
    );

    press(cx, "secondary-s");
    let view = managed(&workspace, cx);
    assert_eq!(view.saving, Some("asked"));
    assert_eq!(view.questions.len(), 1);
    assert!(
        hear(&heard, |h| h.edited.is_empty()),
        "nothing was sent yet"
    );
    press(cx, "enter");
    assert!(
        hear(&heard, |h| h.edited.is_empty()),
        "enter agrees to nothing"
    );
    press(cx, "escape");
    let view = managed(&workspace, cx);
    assert_eq!((view.saving, view.changes), (None, 2), "the changes stay");

    press(cx, "secondary-s");
    press(cx, "y");
    hear(&heard, |h| {
        let sent = h.edited.first().expect("the user agreed");
        assert_eq!(sent.len(), 2);
        let join = sent
            .iter()
            .find(|c| c.edit == RoomEdit::Join(JoinRule::Public, Vec::new()))
            .expect("who can join is among them");
        assert_eq!(join.agreed, Some(Question::Setting(Warning::AnyoneJoins)));
    });
    let view = managed(&workspace, cx);
    assert_eq!((view.saving, view.changes, view.problems), (None, 0, 0));
    let mut now = room(100);
    now.now.join = JoinRule::Public;
    now.levels.invite = 50;
    deliver(&workspace, cx, now);
    let view = managed(&workspace, cx);
    assert_eq!(view.line("join").value, "Anyone");
    assert_eq!(view.changes, 0);
}

/// What another administrator changes meanwhile is shown, and the changes
/// made here stay. What did not come through stays a change, with why.
#[gpui::test]
fn an_edit_elsewhere_keeps_the_changes_made_here(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    let at = managed(&workspace, cx).at("topic");
    select(cx, at);
    press(cx, "enter");
    cx.simulate_input(" and seeds");
    cx.run_until_parked();
    press(cx, "escape");
    let mut now = room(100);
    now.name = Some("Orchard".to_owned());
    deliver(&workspace, cx, now);
    let view = managed(&workspace, cx);
    assert_eq!(view.line("name").value, "7 chars", "the new name is shown");
    assert!(!view.line("name").changed);
    assert!(view.line("topic").changed);
    assert_eq!(view.changes, 1);
    press(cx, "secondary-s");
    assert_eq!(hear(&heard, |h| h.edited.len()), 1, "nothing to ask about");
    let view = managed(&workspace, cx);
    assert_eq!((view.changes, view.problems), (1, 1));
    press(cx, "shift-u");
    let view = managed(&workspace, cx);
    assert_eq!((view.changes, view.problems), (0, 0));
    assert_eq!(view.line("topic").value, "6 chars");
}

/// The name and the topic can be encrypted where `labs.encrypted_state` says
/// so: with the messages, after a question, and not back (D1093). What could
/// not be sent encrypted is said.
#[gpui::test]
fn the_name_of_a_room_is_encrypted_after_a_question(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    let view = managed(&workspace, cx);
    assert!(view.lines.iter().all(|l| l.line != "encrypt_state"));

    with_labs(&workspace, cx);
    deliver(&workspace, cx, room(100));
    let at = managed(&workspace, cx).at("encrypt_state");
    select(cx, at);
    press(cx, "enter");
    let view = managed(&workspace, cx);
    assert_eq!(view.line("encrypt_state").value, "on");
    assert_eq!(view.line("encrypt").value, "on", "its messages with it");
    select(cx, view.at("encrypt"));
    press(cx, "enter");
    let view = managed(&workspace, cx);
    assert_eq!(view.line("encrypt_state").value, "off", "not without them");
    assert_eq!(view.changes, 0);

    select(cx, at);
    press(cx, "enter secondary-s");
    let view = managed(&workspace, cx);
    assert_eq!((view.saving, view.questions.len()), (Some("asked"), 1));
    press(cx, "y");
    hear(&heard, |h| {
        let sent = h.edited.first().expect("the user agreed");
        let edits: Vec<_> = sent.iter().map(|change| &change.edit).collect();
        assert_eq!(edits, [&RoomEdit::EncryptState], "one event does both");
    });
    let view = managed(&workspace, cx);
    assert_eq!((view.saving, view.changes, view.problems), (None, 0, 1));
}

/// While a member's changed identity would hold the name back, encrypting it
/// asks nothing and changes nothing, and the view says what to do first
/// (D1144).
#[gpui::test]
fn encrypting_the_name_waits_for_a_changed_identity(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    with_labs(&workspace, cx);
    heard.lock().expect("no thread panicked with it").identity = true;
    for (encrypted, first) in [
        (false, "Encrypt the messages alone first"),
        (true, "in the bar over the room's composer"),
    ] {
        let mut now = room(100);
        now.now.encrypted = encrypted;
        deliver(&workspace, cx, now);
        let at = managed(&workspace, cx).at("encrypt_state");
        select(cx, at);
        if !encrypted {
            press(cx, "enter");
        }
        press(cx, "secondary-s");
        let view = managed(&workspace, cx);
        assert_eq!((view.saving, view.changes, view.problems), (None, 1, 1));
        let said = workspace.read_with(cx, |ws, _| ws.manage.said());
        assert!(said.contains("is not turned on"), "{said}");
        assert!(said.contains(first), "{said}");
    }
    assert!(hear(&heard, |h| h.edited.is_empty()), "nothing was sent");
}

/// A room whose name is encrypted says so whatever the setting is, does not
/// turn it off, and sends it again by key, by button and by command (D1094).
#[gpui::test]
fn an_encrypted_name_is_sent_again(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    press(cx, "s");
    assert!(
        hear(&heard, |h| h.resent.is_empty()),
        "nothing is encrypted"
    );

    let mut now = room(100);
    now.now.encrypted = true;
    now.state_encrypted = true;
    deliver(&workspace, cx, now);
    let at = managed(&workspace, cx).at("encrypt_state");
    select(cx, at);
    press(cx, "enter");
    let view = managed(&workspace, cx);
    assert_eq!(view.line("encrypt_state").value, "on");
    assert_eq!(view.changes, 0, "it stays on");
    press(cx, "s");
    assert_eq!(hear(&heard, |h| h.resent.clone()), [1]);
    let said = workspace.read_with(cx, |ws, _| ws.notice.clone());
    assert!(said.is_some_and(|said| said.contains("Sent 2 settings")));
    let button = drawn(cx, "kyubi.panel.manage.", "encrypt_state.resend");
    click(cx, button);
    assert_eq!(hear(&heard, |h| h.resent.clone()), [1, 1]);
}

/// Someone without the power sees the same view and changes nothing.
#[gpui::test]
fn a_member_without_the_power_only_reads(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    open_manage(&workspace, cx, 0);
    let view = managed(&workspace, cx);
    assert!(view.lines.iter().all(|l| l.locked), "{:?}", view.lines);
    let at = view.at("join");
    select(cx, at);
    press(cx, "l enter x");
    let view = managed(&workspace, cx);
    assert_eq!((view.selected, view.changes), (at, 0));
    press(cx, "secondary-s");
    assert!(hear(&heard, |h| h.checked.is_empty()));
}

/// A server is shut out by its line, by mouse or by key, and by a name
/// typed; the account's own server never is. A server already covered by
/// another entry is not let in by its line.
#[gpui::test]
fn servers_are_shut_out_and_let_in(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    let own = managed(&workspace, cx).first("server.");
    let other = own + 1;
    let value = |cx: &mut VisualTestContext, at: usize| {
        let view = managed(&workspace, cx);
        view.lines.get(at).map(|l| (l.value.clone(), l.changed))
    };
    select(cx, own);
    press(cx, "x");
    assert_eq!(value(cx, own), Some(("let_in".to_owned(), false)));
    select(cx, other);
    let at = drawn(
        cx,
        "kyubi.panel.manage.",
        &format!("server.{other}.shut_out"),
    );
    click(cx, at);
    let view = managed(&workspace, cx);
    // The entry it made stands above the servers.
    assert_eq!(view.changes, 1);
    let other = other + 1;
    assert_eq!(value(cx, other), Some(("shut_out".to_owned(), true)));
    assert_eq!(view.selected, other, "the selection stays on the server");
    press(cx, "u");
    assert_eq!(managed(&workspace, cx).changes, 0);

    // The same by a pattern, typed.
    let at = managed(&workspace, cx).at("new_entry");
    select(cx, at);
    press(cx, "enter");
    cx.simulate_input("sp*.example.org");
    cx.run_until_parked();
    press(cx, "enter escape");
    let view = managed(&workspace, cx);
    assert_eq!(view.changes, 1);
    let other = view.first("server.") + 1;
    assert_eq!(value(cx, other), Some(("shut_out".to_owned(), true)));
    select(cx, other);
    press(cx, "x");
    assert_eq!(
        managed(&workspace, cx).changes,
        1,
        "the pattern is what shuts it out"
    );

    // An entry of the list is taken off and put back.
    let old = managed(&workspace, cx).first("entry.") + 1;
    select(cx, old);
    press(cx, "x");
    assert_eq!(value(cx, old), Some(("deny, taken off".to_owned(), true)));
    press(cx, "x");
    assert_eq!(value(cx, old), Some(("deny".to_owned(), false)));

    press(cx, "secondary-s");
    assert_eq!(managed(&workspace, cx).questions.len(), 1);
    press(cx, "y");
    hear(&heard, |h| {
        let sent = h.edited.first().and_then(|e| e.first());
        match sent.map(|c| &c.edit) {
            Some(RoomEdit::Servers(edit)) => {
                assert_eq!(edit.deny_add, ["sp*.example.org"]);
                assert!(edit.deny_remove.is_empty() && edit.allow_remove.is_empty());
            }
            _ => panic!("the list is what was changed"),
        }
    });
}

/// A name with a port, or none at all, is no entry.
#[gpui::test]
fn an_entry_that_can_be_none_is_not_taken(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    let at = managed(&workspace, cx).at("new_entry");
    for typed in ["", "example.org:8448", "exa mple.org"] {
        select(cx, at);
        press(cx, "enter");
        cx.simulate_input(typed);
        cx.run_until_parked();
        press(cx, "enter escape");
        assert_eq!(managed(&workspace, cx).changes, 0, "{typed:?}");
        cx.dispatch_action(manage::Discard);
        cx.run_until_parked();
    }
}

/// By mouse alone: a click on a value chooses it, on a box ticks it, and on
/// the button saves.
#[gpui::test]
fn the_manage_view_works_by_mouse(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    let at = drawn(cx, "kyubi.panel.manage.", ".join.value.1");
    click(cx, at);
    let at = drawn(cx, "kyubi.panel.manage.", ".encrypt.toggle");
    click(cx, at);
    let view = managed(&workspace, cx);
    assert_eq!(view.changes, 2);
    assert_eq!(view.selected, view.at("encrypt"));
    let at = drawn(cx, "kyubi.panel.manage.", ".save");
    click(cx, at);
    hear(&heard, |h| {
        assert_eq!(h.checked.len(), 1);
        let sent = h.edited.first().expect("the fake asks about neither");
        assert!(sent.iter().any(|c| c.edit == RoomEdit::Encrypt));
        assert!(
            sent.iter()
                .any(|c| c.edit == RoomEdit::Join(JoinRule::Knock, Vec::new()))
        );
    });
}

/// The view opens in the place of the room looked at, as its preview, and
/// stays open from the first change on, which the next preview would
/// otherwise take away. A click in a field leaves the keys in it.
#[gpui::test]
fn a_change_keeps_the_manage_view_open(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    let previewed = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let layout = &workspace.read(cx).layout;
            layout.is_preview(layout.focused_panel())
        })
    };
    assert!(previewed(cx));
    let at = drawn(cx, "kyubi.panel.manage.", ".topic.field");
    click(cx, at);
    assert!(previewed(cx), "nothing is changed yet");
    cx.simulate_input("x");
    cx.run_until_parked();
    let view = managed(&workspace, cx);
    assert!(view.line("topic").changed, "the field has the keys");
    assert!(!previewed(cx));
}

/// Where only asking makes a tab, changes that are not saved wait while a
/// room takes the view's place, and a view of the room opened again goes on
/// with them. Its fields are the new panel's.
#[gpui::test]
fn changes_wait_for_the_next_manage_view(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (workspace, _heard, cx) = open(cx);
    cx.dispatch_action(crate::actions::OpenNavigator);
    manage_again(&workspace, cx);
    let first = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    let at = drawn(cx, "kyubi.panel.manage.", ".topic.field");
    click(cx, at);
    cx.simulate_input("x");
    let at = drawn(cx, "kyubi.panel.manage.", ".encrypt.toggle");
    click(cx, at);
    assert_eq!(managed(&workspace, cx).changes, 2);

    look_elsewhere(&workspace, cx);
    let views = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let panels = ws.layout.panels().into_iter();
            panels
                .filter(|p| matches!(ws.panel_kind(*p), PanelKind::Manage(..)))
                .count()
        })
    };
    assert_eq!(views(cx), 0, "no tab was made of it");

    manage_again(&workspace, cx);
    let now = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    assert_ne!(now, first);
    let view = managed(&workspace, cx);
    assert_eq!(view.changes, 2);
    assert!(view.line("topic").changed && view.line("encrypt").changed);
    let start = format!("kyubi.panel.manage.{}.", now.raw());
    let at = drawn(cx, &start, ".topic.field");
    click(cx, at);
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    let view = managed(&workspace, cx);
    assert!(
        !view.line("topic").changed,
        "the new panel hears its fields"
    );

    cx.dispatch_action(crate::actions::Close);
    cx.run_until_parked();
    manage_again(&workspace, cx);
    let view = managed(&workspace, cx);
    assert_eq!(view.changes, 0, "closed by the user, so dropped");
}

/// Opens the Manage view of room 1, and has the account say what it is set
/// to.
fn manage_again(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_manage(0, RoomKey(1), window, cx);
    });
    cx.run_until_parked();
    deliver(workspace, cx, room(100));
}

/// Goes to another room, which takes a preview's place.
fn look_elsewhere(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update_in(cx, |ws, window, cx| {
        ws.preview_room(0, RoomKey(2), true, window, cx);
    });
    cx.run_until_parked();
}

/// A save goes on while its view makes way: what it did is no change any
/// more in the view opened next, whether that opens before the answer or
/// after it, and what it did not do still is one.
#[gpui::test]
fn a_save_ends_in_the_next_manage_view(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (workspace, heard, cx) = open(cx);
    cx.dispatch_action(crate::actions::OpenNavigator);
    for before in [true, false] {
        manage_again(&workspace, cx);
        let at = managed(&workspace, cx).at("encrypt");
        select(cx, at);
        press(cx, "enter");
        let at = managed(&workspace, cx).at("level.invite");
        select(cx, at);
        press(cx, "l");
        assert_eq!(managed(&workspace, cx).changes, 2);
        // The look goes through, and the save itself waits.
        heard.lock().expect("nobody panicked").hold = true;
        press(cx, "secondary-s");
        answer_held(&heard, cx, &[EditAnswer::Ready, EditAnswer::Ready]);
        assert_eq!(managed(&workspace, cx).saving, Some("saving"));

        look_elsewhere(&workspace, cx);
        let done = [EditAnswer::Done, EditAnswer::Failed(Failure::NotAllowed)];
        if before {
            manage_again(&workspace, cx);
            assert_eq!(managed(&workspace, cx).saving, Some("saving"));
            answer_held(&heard, cx, &done);
        } else {
            answer_held(&heard, cx, &done);
            manage_again(&workspace, cx);
        }
        let view = managed(&workspace, cx);
        assert_eq!((view.saving, view.changes), (None, 1), "{before}");
        heard.lock().expect("nobody panicked").hold = false;
        cx.dispatch_action(crate::actions::Close);
        cx.run_until_parked();
    }
}

/// Answers the changes that are held back, in their order.
fn answer_held(heard: &Mutex<Heard>, cx: &mut VisualTestContext, answers: &[EditAnswer]) {
    let held = heard.lock().expect("nobody panicked").held.pop();
    let (_, channel) = held.expect("the account was asked");
    let to = channel
        .downcast::<UnboundedSender<(usize, EditAnswer)>>()
        .expect("changes were asked about");
    for answer in answers.iter().cloned().enumerate() {
        let _sent = to.send(answer);
    }
    drop(to);
    cx.run_until_parked();
}

/// A picture that is ready only once its view has made way waits with the
/// room's other changes, as does the reason where there is none. The view
/// opened next can save either way.
#[gpui::test]
fn a_picture_comes_to_the_next_manage_view(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let (workspace, _heard, cx) = open(cx);
    cx.dispatch_action(crate::actions::OpenNavigator);
    for good in [true, false] {
        manage_again(&workspace, cx);
        let asked = workspace.update(cx, |ws, _| {
            let panel = ws.layout.focused_panel().raw();
            let other = ws.manage.cleans_picture(panel, (0, RoomKey(2)));
            assert_eq!(other, None, "the panel shows another room");
            ws.manage.cleans_picture(panel, (0, RoomKey(1)))
        });
        press(cx, "secondary-s");
        assert_eq!(
            said(&workspace, cx),
            "Refused: the picture is not ready yet"
        );
        look_elsewhere(&workspace, cx);
        let file = if good { png() } else { Vec::new() };
        let picture = a_cleaned_picture(AcctId::new_random(), file);
        workspace.update(cx, |ws, cx| {
            assert!(ws.manage.waits_in(0, RoomKey(1)));
            let picture = picture.map_err(|why| why.to_string());
            ws.picture_cleaned(asked.expect("the panel's room"), picture, cx);
        });
        manage_again(&workspace, cx);
        let view = managed(&workspace, cx);
        assert_eq!(view.changes, usize::from(good));
        assert_eq!(view.problems, usize::from(!good));
        press(cx, "secondary-s");
        assert_ne!(
            said(&workspace, cx),
            "Refused: the picture is not ready yet"
        );
        cx.dispatch_action(crate::actions::Close);
        cx.run_until_parked();
    }
}

/// A file chosen while the changes are being saved is not taken: what comes
/// of it would pass for saved.
#[gpui::test]
fn no_picture_is_taken_during_a_save(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    let at = managed(&workspace, cx).at("encrypt");
    select(cx, at);
    press(cx, "enter");
    press(cx, "p");
    assert!(cx.did_prompt_for_paths(), "the dialog");
    heard.lock().expect("nobody panicked").hold = true;
    press(cx, "secondary-s");
    cx.simulate_path_prompt_response(|_| Some(vec!["tea.png".into()]));
    cx.run_until_parked();
    assert_eq!(said(&workspace, cx), "Refused: the changes are being saved");
    assert!(
        workspace.update(cx, |ws, _| ws.manage.pending() == 1),
        "the save alone"
    );
}

/// What the status line says.
fn said(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    let said = cx.update(|_, cx| workspace.read(cx).status.clone());
    said.map_or_default(|line| line.text().to_string())
}

/// A small PNG.
fn png() -> Vec<u8> {
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(8, 8, image::Rgba([30, 120, 60, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("a picture");
    png.into_inner()
}

/// Another account in the same room gets nothing of the changes that wait,
/// and an account that is removed takes its own with it.
#[gpui::test]
fn changes_wait_for_their_own_account(cx: &mut TestAppContext) {
    only_when_asked(cx);
    let handles = (0..2).map(|_| {
        let handle: Arc<dyn AccountHandle> = Arc::new(Moderating {
            acct: AcctId::new_random(),
            heard: Arc::default(),
        });
        handle
    });
    let (workspace, cx) = workspace_of(cx, handles.collect());
    cx.dispatch_action(crate::actions::OpenNavigator);
    manage_again(&workspace, cx);
    let at = managed(&workspace, cx).at("encrypt");
    select(cx, at);
    press(cx, "enter");
    assert_eq!(managed(&workspace, cx).changes, 1);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_manage(1, RoomKey(1), window, cx);
    });
    cx.run_until_parked();
    workspace.update(cx, |ws, cx| {
        let event = RoomEvent {
            room: RoomKey(1),
            outcome: Ok(Box::new(room(100))),
        };
        ws.manage_event(1, ModerationEvent::Room(event), cx);
    });
    cx.run_until_parked();
    assert_eq!(managed(&workspace, cx).changes, 0);
    workspace.update(cx, |ws, cx| {
        assert!(ws.manage.waits_in(0, RoomKey(1)));
        ws.account_removed(0, cx);
        assert!(!ws.manage.waits_in(0, RoomKey(1)));
    });
}

/// What is drawn stays where it is as a server's name is typed, so that the
/// button beside the field is under the pointer still, and as the question
/// before a save takes the controls above away.
#[gpui::test]
fn nothing_moves_as_a_name_is_typed_or_a_save_asks(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    let at = managed(&workspace, cx).at("new_entry");
    select(cx, at);
    let shut_out =
        |cx: &mut VisualTestContext| drawn(cx, "kyubi.panel.manage.", ".new_entry.shut_out");
    let before = shut_out(cx);
    press(cx, "enter");
    cx.simulate_input("nobody.example.org");
    cx.run_until_parked();
    assert_eq!(shut_out(cx), before);
    click(cx, before);
    assert_eq!(managed(&workspace, cx).changes, 1);

    let line = |cx: &mut VisualTestContext| drawn(cx, "kyubi.panel.manage.", ".level.everyone");
    let at = managed(&workspace, cx).at("new_entry");
    select(cx, at);
    let before = line(cx);
    press(cx, "secondary-s");
    assert_eq!(managed(&workspace, cx).questions.len(), 1);
    assert_eq!(line(cx), before);
}

/// A power level that is no role is typed as a number.
#[gpui::test]
fn a_permission_takes_any_number(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    let at = managed(&workspace, cx).at("level.delete");
    select(cx, at);
    press(cx, "enter");
    cx.simulate_input("60");
    cx.run_until_parked();
    press(cx, "enter");
    assert_eq!(managed(&workspace, cx).line("level.delete").value, "60");
    press(cx, "secondary-s");
    hear(&heard, |h| {
        let sent = h.edited.first().and_then(|e| e.first());
        match sent.map(|c| &c.edit) {
            Some(RoomEdit::Levels(levels)) => {
                let [change] = levels.as_slice() else {
                    panic!("only what was changed is sent")
                };
                assert!(change.name == LevelName::Redact && change.level == Some(60));
            }
            _ => panic!("a permission is what was changed"),
        }
    });
}

/// In a narrow panel a long value wraps within it, and what stands under a
/// line, such as who could change it, keeps clear of the next section.
#[gpui::test]
fn a_narrow_manage_view_shows_its_lines_whole(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    workspace.update(cx, |ws, _| {
        let model = ws.accounts.get_mut(0).expect("the test's account");
        model.rooms = [entry(1, "general", false), entry(2, "Work", true)]
            .into_iter()
            .collect();
    });
    open_manage(&workspace, cx, 50);
    let mut now = room(50);
    now.joins = vec![JoinRule::Invite, JoinRule::KnockRestricted];
    now.let_in = vec![RoomKey(2), RoomKey(9)];
    let encryption = "m.room.encryption".to_owned();
    now.levels.events.insert(encryption, 100);
    deliver(&workspace, cx, now);
    cx.simulate_resize(gpui::size(gpui::px(340.), gpui::px(900.)));
    cx.run_until_parked();
    let view = managed(&workspace, cx);
    let (line, join) = (view.at("encrypt"), view.at("join"));
    let mut bounds = |selector: String| {
        cx.debug_bounds(selector.clone().leak())
            .unwrap_or_else(|| panic!("{selector} is not drawn"))
    };
    let who = bounds(format!("manage-who-{line}"));
    let next = bounds("manage-section-Access".to_owned());
    assert!(next.top() >= who.bottom(), "{next:?} {who:?}");
    let short = bounds(format!("manage-value-{join}-0"));
    let long = bounds(format!("manage-value-{join}-1"));
    assert!(long.right() <= gpui::px(340.), "{long:?}");
    assert!(long.size.height > short.size.height, "{long:?} {short:?}");
}

/// The Manage view fills its panel, however wide that is, unless
/// `interface.panels.page_width` says how wide a page gets (D1260).
#[gpui::test]
fn a_page_fills_its_panel_unless_a_width_is_set(cx: &mut TestAppContext) {
    use super::super::stage_tests::Config;
    use crate::settings::SettingsGlobal;

    let (workspace, _heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    cx.simulate_resize(gpui::size(gpui::px(2400.), gpui::px(900.)));
    let mut width = |file: &str| {
        let config = Config::new(&[]);
        config.write("settings.jsonc", file);
        let settings = config.load();
        cx.update(|_, cx| cx.set_global(SettingsGlobal(settings)));
        workspace.update_in(cx, Workspace::apply_appearance);
        cx.run_until_parked();
        let heading = cx.debug_bounds("manage-section-Access");
        f32::from(heading.expect("the section is drawn").size.width)
    };
    let whole = width("{}");
    assert!(whole > 1500., "{whole}");
    // The page's own padding is in its width.
    let set = width(r#"{ "interface.panels.page_width": 600 }"#);
    assert!((560.0..600.0).contains(&set), "{set}");
    assert!((width(r#"{ "interface.panels.page_width": "auto" }"#) - whole).abs() < 1.);
    assert!((width(r#"{ "interface.panels.page_width": 4000 }"#) - whole).abs() < 1.);
}

/// Who can join names the rooms whose members it lets in, and those are the
/// ones it is saved with.
#[gpui::test]
fn a_join_rule_names_the_rooms_it_lets_in(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    workspace.update(cx, |ws, _| {
        let model = ws.accounts.get_mut(0).expect("the test's account");
        model.rooms = [entry(1, "general", false), entry(2, "Work", true)]
            .into_iter()
            .collect();
    });
    open_manage(&workspace, cx, 100);
    let mut now = room(100);
    now.joins = vec![JoinRule::Invite, JoinRule::Restricted];
    now.let_in = vec![RoomKey(2), RoomKey(9)];
    deliver(&workspace, cx, now);
    let values = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel().raw();
        ws.manage_values(panel, &Line::Join)
    });
    let texts: Vec<&str> = values.iter().map(|(text, _)| text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "People who are invited",
            "Members of Work and 1 room you are not in, and people who are invited",
        ]
    );
    let at = managed(&workspace, cx).at("join");
    select(cx, at);
    press(cx, "l secondary-s");
    hear(&heard, |h| {
        let sent = h.edited.first().and_then(|e| e.first());
        let rooms = vec![RoomKey(2), RoomKey(9)];
        let edit = sent.map(|c| &c.edit);
        assert!(
            matches!(edit, Some(RoomEdit::Join(JoinRule::Restricted, named)) if *named == rooms)
        );
    });
}

/// A server list that could not be read this time leaves the changes to it,
/// and the servers, as they were.
#[gpui::test]
fn a_failed_read_keeps_the_changes_to_the_servers(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    let other = managed(&workspace, cx).first("server.") + 1;
    select(cx, other);
    press(cx, "x");
    let before = managed(&workspace, cx);
    assert_eq!(before.changes, 1);
    let mut now = room(100);
    now.servers = Err(Failure::Unreadable);
    now.present = Err(Failure::Unreadable);
    deliver(&workspace, cx, now);
    let after = managed(&workspace, cx);
    assert_eq!(after.changes, 1);
    assert_eq!(after.lines.len(), before.lines.len());
}

/// A name a field cannot hold as it is, with a line break in it, is no
/// change, and the next one still comes in.
#[gpui::test]
fn a_name_with_a_line_break_is_no_change(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    let mut now = room(100);
    now.name = Some("Kitchen\n\tgarden".to_owned());
    now.topic = Topic::plain("Plants\r\nand\ttools");
    deliver(&workspace, cx, now);
    assert_eq!(managed(&workspace, cx).changes, 0);
    let mut now = room(100);
    now.name = Some("Yard".to_owned());
    deliver(&workspace, cx, now);
    let view = managed(&workspace, cx);
    assert_eq!(view.changes, 0);
    assert_eq!(view.line("name").value, "4 chars");
}

/// A picture is chosen from a file and waits with the other changes, drawn as
/// it would be uploaded. Nothing goes to the room before it is saved, a closed
/// dialog and a file that is no picture change nothing, and `x` takes the
/// change back, or the picture the room has.
#[gpui::test]
fn a_picture_waits_to_be_saved(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    let at = managed(&workspace, cx).at("picture");
    assert_eq!(managed(&workspace, cx).line("picture").value, "none");
    let file = std::env::temp_dir().join(format!("kyubi-room-{}", std::process::id()));
    let choose = |cx: &mut VisualTestContext, bytes: Option<&[u8]>| {
        assert!(cx.did_prompt_for_paths(), "the dialog");
        if let Some(bytes) = bytes {
            std::fs::write(&file, bytes).expect("a file");
        }
        cx.simulate_path_prompt_response(|_| bytes.map(|_| vec![file.clone()]));
        cx.run_until_parked();
    };
    select(cx, at);
    press(cx, "enter");
    choose(cx, None);
    press(cx, "p");
    choose(cx, Some(b"no picture"));
    let why = "No new picture: that file is not a JPEG, PNG, WebP or GIF picture";
    assert_eq!(said(&workspace, cx), why);
    assert_eq!(managed(&workspace, cx).changes, 0);

    press(cx, "p");
    choose(cx, Some(&png()));
    let view = managed(&workspace, cx);
    assert_eq!(view.line("picture").value, "new");
    assert!(view.line("picture").changed && view.changes == 1);
    assert!(hear(&heard, |h| h.checked.is_empty() && h.edited.is_empty()));
    press(cx, "x");
    assert_eq!(managed(&workspace, cx).changes, 0, "taken back");

    let path = file.to_string_lossy().into_owned();
    cx.dispatch_action(manage::SetPicture { path: Some(path) });
    cx.run_until_parked();
    assert!(!cx.did_prompt_for_paths());
    press(cx, "secondary-s");
    let edited = hear(&heard, |h| h.edited.clone());
    assert!(
        matches!(edited[0][0].edit, RoomEdit::Picture(Some(_))),
        "{edited:?}"
    );
    let _gone = std::fs::remove_file(&file);

    let mut with = room(100);
    with.picture = true;
    deliver(&workspace, cx, with);
    let view = managed(&workspace, cx);
    assert_eq!(view.line("picture").value, "set");
    assert_eq!(view.changes, 0);
    press(cx, "x");
    assert_eq!(managed(&workspace, cx).line("picture").value, "none");
    press(cx, "secondary-s");
    let edited = hear(&heard, |h| h.edited.clone());
    assert_eq!(edited[1][0].edit, RoomEdit::Picture(None));
}

/// Who may not change the picture is offered no button for it, and told who
/// may.
#[gpui::test]
fn a_picture_needs_the_power_for_it(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = open(cx);
    open_manage(&workspace, cx, 0);
    let at = managed(&workspace, cx).at("picture");
    assert!(managed(&workspace, cx).line("picture").locked);
    select(cx, at);
    press(cx, "p");
    assert!(!cx.did_prompt_for_paths());
}
