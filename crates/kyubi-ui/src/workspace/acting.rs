// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Acts on people: removing, banning, unbanning, letting in, and changing
//! someone's role, for one person or many
//! ([D470, D473](../../../../docs/architecture.md#decision-records)).
//!
//! Every screen and every command hands its list to
//! [`Workspace::act_on`]: the people, each in a room, one act and one
//! reason. The account's actor asks the core about each of them
//! (`kyubi_matrix::account::moderation`), and what the core asks about
//! first is shown here in one question, which names everybody in the list
//! and says why someone is left out. The list is fixed when the question is
//! shown. `moderate::Confirm` (`y`, `secondary-enter`) sends back exactly
//! what was shown, `moderate::Cancel` (`n`, `escape`) closes the question,
//! and while requests go out it stops the rest. `enter` alone never acts.
//!
//! There is one question in a window. What was agreed to is a background
//! task (`tasks.rs`, D680), which pauses it, cancels it and keeps what came
//! of it: the question may go to the background, its panel may close and
//! another command may ask meanwhile, and the work goes on.
//!
//! Names are other people's text and are drawn as such. A user ID is drawn
//! and is in no label, snapshot or log (D92). The reason is the user's
//! text: its field publishes no value, and the snapshot has its length.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;

use gpui::{
    AsyncWindowContext, Context, Entity, Focusable as _, InteractiveElement, Subscription,
    UniformListScrollHandle, WeakEntity, Window,
};
use gpui_base::input::{InputEvent, InputState};
use kyubi_core::cleanup::offers_to_delete;
use kyubi_core::moderation::{Act, ActQuestion, Lasting, Refusal};
use kyubi_core::navigator::Step;
use kyubi_core::sweep::Range;
use kyubi_core::tasks::Item;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::members::{Power, Role as MemberRole};
use kyubi_matrix::account::moderation::{
    Answer, Batch, Failure, ModerationCommand, Pair, Rights, Stopper, act_name,
};
use kyubi_matrix::account::reach::OwnAsked;
use kyubi_matrix::account::read_only::HeldBack;
use kyubi_matrix::account::rows::{Membership, RoomKey, TimelineRow, UserKey};
use kyubi_matrix::account::steer::Stop;
use kyubi_matrix::reason::Reason;

use super::cleaning::{self, CleanUp};
use super::reason_field::{one_line, reason_field, typed};
use super::share_ahead::{Ahead, AheadSnap};
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::tasks::job::{Doing, Job, Ready, next_answers};
use super::tasks::{About, What, failed_item};
use super::typed_in::TypedIn;
use super::{PanelKind, Workspace, move_in};
use crate::views::ViewKind;

/// The question's actions (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument struct holds an integer"
    )]

    gpui::actions!(
        moderate,
        [
            /// Do what the open question asks about, to everybody it
            /// lists who can be acted on; once it is over, try the ones
            /// that failed again.
            Confirm,
            /// Close the question and do nothing; while requests go out,
            /// stop the rest.
            Cancel,
            /// Put the keys in the question's field: the reason, or the
            /// power level.
            FocusField,
            /// Go back from the question's field to its buttons.
            LeaveField,
            /// Choose the next role in the question.
            NextRole,
            /// Choose the previous role in the question.
            PrevRole,
            /// Go on with invitations that did not go through, without
            /// sharing the room's earlier messages.
            WithoutHistory,
            /// Take in the rooms of the space the question is about, or
            /// leave them out again.
            ToggleSpaceRooms,
            /// Choose the next span for deleting their messages too: none,
            /// the last hour, the last day or the last week.
            NextDelete,
            /// Choose the previous span for deleting their messages too.
            PrevDelete,
        ]
    );

    /// Choose how far back the messages of whoever is removed or banned are
    /// deleted too.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = moderate)]
    #[serde(deny_unknown_fields)]
    pub struct SetDelete {
        /// A time such as `1h`, `1d` or `1w`; none deletes nothing.
        #[serde(default)]
        pub past: Option<String>,
    }

    /// Choose the power level the question gives.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = moderate)]
    pub struct SetLevel {
        /// The power level.
        pub level: i64,
    }
}

/// Listens to the actions above on the workspace's root.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &mut Context<'_, Workspace>) -> E {
    root.on_action(cx.listener(|this, _: &actions::Confirm, w, cx| {
        this.confirm_acting(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Cancel, w, cx| {
        this.cancel_acting(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::FocusField, w, cx| {
        this.focus_acting_field(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::LeaveField, w, cx| {
        this.sync_focus(w, cx);
        cx.notify();
    }))
    .on_action(cx.listener(|this, _: &actions::NextRole, w, cx| {
        this.step_role(Step::Next, w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::PrevRole, w, cx| {
        this.step_role(Step::Prev, w, cx);
    }))
    .on_action(cx.listener(|this, a: &actions::SetLevel, w, cx| {
        this.set_acting_level(a.level, w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::WithoutHistory, w, cx| {
        this.invite_without_history(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::ToggleSpaceRooms, w, cx| {
        this.toggle_space_rooms(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::NextDelete, _, cx| {
        this.step_delete(Step::Next, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::PrevDelete, _, cx| {
        this.step_delete(Step::Prev, cx);
    }))
    .on_action(cx.listener(|this, a: &actions::SetDelete, _, cx| {
        this.set_delete(a.past.as_deref(), cx);
    }))
}

/// The power levels that have a name, highest first. The room's own level
/// for everyone comes after them.
pub(super) const ROLES: [(&str, i64); 2] = [("Admin", 100), ("Moderator", 50)];

/// A role in a room as a list of rooms or a menu says it (D443).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RoleWords {
    /// The role's name, or the power level where that has none.
    pub(super) short: String,
    /// The same with the exact power level.
    pub(super) exact: String,
    /// Whether it is more than an ordinary member's.
    pub(super) leads: bool,
}

/// What to call `role` with `power`, in a room where whoever has no level of
/// their own has `everyone`. A power level that is none of the named
/// ones is said as the number it is: rounded to a name, it would claim
/// another level.
pub(super) fn role_words(role: MemberRole, power: Power, everyone: i64) -> RoleWords {
    let leads = role != MemberRole::User;
    let Power::Level(level) = power else {
        return RoleWords {
            short: "Creator".to_owned(),
            exact: "Creator".to_owned(),
            leads,
        };
    };
    let mut named = ROLES.into_iter().chain([("Member", everyone)]);
    match named.find(|(_, of)| *of == level) {
        Some((name, _)) => RoleWords {
            short: name.to_owned(),
            exact: format!("{name}, power level {level}"),
            leads,
        },
        None => RoleWords {
            short: format!("Power {level}"),
            exact: format!("Power level {level}"),
            leads,
        },
    }
}

/// Someone to act on, in one room.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Target {
    pub(super) room: RoomKey,
    pub(super) user: UserKey,
    /// Their display name in the room, if they set one.
    pub(super) name: Option<String>,
    /// Their user ID, where the view has it. Text to draw only (D92).
    pub(super) id: Option<String>,
}

/// What a screen or a command asks for.
pub(super) struct Wanted {
    /// The account that acts, by its index.
    pub(super) account: usize,
    pub(super) act: Act,
    pub(super) targets: Vec<Target>,
    /// The reason to start with; the question lets the user change it.
    pub(super) reason: String,
    /// Whether it answers people who asked to join: nobody is let in who does
    /// not ask any more (MO-24), nor by a press that was meant for somebody
    /// before them in the list (IB-34).
    pub(super) answers: bool,
    /// Whether the list came from a pattern or from "everywhere".
    pub(super) pattern: bool,
    /// Whether a command came with `--yes`.
    pub(super) yes: bool,
    /// Whether the role is still to be chosen, so that the question opens
    /// whatever the core says of the one it starts with.
    pub(super) choose: bool,
    /// Whether to show only what would happen: the question then has nothing
    /// to agree to.
    pub(super) dry: bool,
    /// How far back a command has their messages deleted too, as it was
    /// typed and read by `cleaning::past`.
    pub(super) delete: Option<String>,
    /// The list is of who joined a room lately (D1262), and of so many more
    /// it is not known.
    pub(super) joined: Option<usize>,
    /// The composer it was typed in, where it is a command. The command
    /// leaves it once this is under way.
    pub(super) typed: Option<TypedIn>,
}

impl Target {
    /// The sender `user` of `row` in `room`, named as the row names them.
    pub(super) fn sender(room: RoomKey, user: UserKey, row: &TimelineRow) -> Self {
        let by_id = row.named_by_id();
        Self {
            room,
            user,
            name: (!by_id).then(|| row.sender_name.clone()),
            id: by_id.then(|| row.sender_name.clone()),
        }
    }
}

impl Wanted {
    /// `act` on people chosen one by one on screen, by account `account`.
    pub(super) const fn chosen(account: usize, act: Act, targets: Vec<Target>) -> Self {
        Self {
            account,
            act,
            targets,
            reason: String::new(),
            answers: false,
            pattern: false,
            yes: false,
            choose: false,
            dry: false,
            delete: None,
            joined: None,
            typed: None,
        }
    }
}

/// How far a question has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    /// The account is asked about each person.
    Checking,
    /// It waits for the user.
    Asked,
    /// The user agreed, and requests go out.
    Acting,
    /// Every request has its answer, and not all were done.
    Finished,
}

impl Stage {
    const fn name(self) -> &'static str {
        match self {
            Self::Checking => "checking",
            Self::Asked => "asked",
            Self::Acting => "acting",
            Self::Finished => "finished",
        }
    }
}

/// What a run of the question's list is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Run {
    /// To say what would happen.
    Ask,
    /// To act without a question, where the core asks none. Messages are
    /// deleted after it only where `--yes` was given.
    Straight,
    /// To do what the question on screen said, which the user agreed to.
    Agreed,
}

/// One person in one room, and what the account answered.
pub(super) struct Listed {
    pub(super) target: Target,
    pub(super) answer: Option<Answer>,
    /// What the user agreed to about an account of their own, once they
    /// went on with the question that said so (D821).
    own: Option<OwnAsked>,
}

impl Listed {
    /// Whether agreeing sends this one.
    fn goes(&self) -> bool {
        matches!(
            self.answer,
            Some(Answer::Ready | Answer::Asks(_) | Answer::AsksOwn(_))
        )
    }

    /// What there is to ask of an account of the user's own.
    const fn own_asked(&self) -> Option<OwnAsked> {
        match self.answer {
            Some(Answer::AsksOwn(asked)) => Some(asked),
            _ => None,
        }
    }

    /// Whether another try could do it. Somebody who is invited, if without
    /// the reason, cannot be invited again.
    fn failed(&self) -> bool {
        matches!(self.answer, Some(Answer::Failed(failure)) if failure != Failure::ReasonNotSent)
    }
}

/// The open question.
pub(super) struct Acting {
    /// Which of the window's questions it is, so that an answer never
    /// reaches a later one.
    id: u64,
    /// The panel it is drawn in, by its `PanelId`.
    panel: u64,
    /// Whether the panel's member sidebar had the keys, to get them back.
    sidebar: bool,
    pub(super) account: usize,
    pub(super) act: Act,
    /// Whether it is about people who ask to join alone, so that it speaks
    /// of their requests.
    pub(super) asking: bool,
    /// Who was asked for, before the rooms of a space were taken in.
    asked_for: Vec<Target>,
    pub(super) listed: Vec<Listed>,
    /// The rooms of the space the list is about, where it is about one.
    pub(super) space_rooms: Vec<RoomKey>,
    pub(super) with_rooms: bool,
    /// How far back their messages are deleted too, as `cleaning::past`
    /// reads it; none deletes nothing (D1261).
    pub(super) delete: Option<String>,
    /// The list is of who joined a room lately (D1262), and of so many more
    /// it is not known.
    pub(super) joined: Option<usize>,
    /// Whether the messages of whom an earlier run reached, and of whoever
    /// was gone before it, have been looked for, so that the next one leaves
    /// them out.
    cleaned: bool,
    /// Whether it answers people who asked to join.
    answers: bool,
    pattern: bool,
    yes: bool,
    /// Whether it only shows what would happen.
    pub(super) dry: bool,
    /// Whether invitations go out without the room's history (Q70).
    pub(super) unshared: bool,
    /// What invitations to a space share ahead, once the account has said
    /// what can go along (D1104).
    ahead: Option<Ahead>,
    /// Whether rooms could have shared something, but nobody invited has an
    /// identity to share it with, so that the invitation alone goes out.
    no_identity: bool,
    /// Whether what is typed as the power level is none, so that nothing is
    /// sent for the one before it.
    pub(super) no_level: bool,
    pub(super) stage: Stage,
    /// Whether it is drawn. An act the core asks nothing about is done and
    /// never shown.
    shown: bool,
    /// Where it was typed, for a command.
    typed: Option<TypedIn>,
    /// The run whose answers count.
    run: u64,
    /// Ends a run that only asks what would happen.
    stopper: Option<Stopper>,
    /// The background task it became, or the one it asks about again.
    task: Option<u64>,
    pub(super) reason: Entity<InputState>,
    /// The power level as a number, for a change of role.
    pub(super) level: Entity<InputState>,
    /// The power level of whoever has none of their own in the first room.
    pub(super) everyone: i64,
    pub(super) scroll: UniformListScrollHandle,
    _typed: Subscription,
}

impl Acting {
    /// The background task its requests go out as, while they do.
    pub(super) fn running(&self) -> Option<u64> {
        self.task.filter(|_| self.stage == Stage::Acting)
    }

    /// What goes with its invitations, unless the user chose to send them
    /// without older messages.
    pub(super) fn ahead(&self) -> Option<&Ahead> {
        self.ahead.as_ref().filter(|_| !self.unshared)
    }

    /// What goes with its invitations, while the user can choose it.
    pub(super) fn ahead_to_choose(&self) -> Option<&Ahead> {
        self.ahead()
            .filter(|_| matches!(self.stage, Stage::Checking | Stage::Asked))
    }

    /// How many people and how many rooms the list has.
    pub(super) fn totals(&self) -> (usize, usize) {
        totals(self.listed.iter().map(|l| &l.target))
    }

    /// How many agreeing would act on; for a dry run, how many the act would
    /// be done to.
    pub(super) fn going(&self) -> usize {
        if self.no_level {
            return 0;
        }
        self.listed.iter().filter(|l| l.goes()).count()
    }

    /// Whether an invitation failed that can go out without the room's
    /// history.
    pub(super) fn can_unshare(&self) -> bool {
        self.stage == Stage::Finished
            && self
                .listed
                .iter()
                .any(|l| l.answer == Some(Answer::Failed(Failure::HistoryUnshared)))
    }

    /// Stops a run that only asks what would happen: once nobody waits for
    /// it, the homeserver is asked no more. A run that acts goes on.
    fn drop_check(&self) {
        if self.stage == Stage::Checking
            && let Some(stopper) = &self.stopper
        {
            stopper.stop();
        }
    }

    /// Whether a try again would do something.
    pub(super) fn retries(&self) -> bool {
        self.listed.iter().any(Listed::failed)
    }

    /// What the account could not take back, for those agreeing would act
    /// on, each once.
    pub(super) fn lasting(&self) -> Vec<Lasting> {
        let mut said = Vec::new();
        for listed in &self.listed {
            if let Some(Answer::Asks(ActQuestion {
                lasting: Some(lasting),
                ..
            })) = listed.answer
                && !said.contains(&lasting)
            {
                said.push(lasting);
            }
        }
        said
    }

    /// What there is to ask of the user's own accounts among the listed
    /// ones: how many they are, the first question, and the user IDs that
    /// the list has.
    pub(super) fn own_accounts(&self) -> Option<(usize, OwnAsked, Vec<&str>)> {
        let own = || {
            let asked = |l: &'_ Listed| l.own_asked();
            self.listed.iter().filter_map(move |l| Some((l, asked(l)?)))
        };
        let (_first, asked) = own().next()?;
        let mut seen = BTreeSet::new();
        let ids = own()
            .filter(|(l, _)| seen.insert(l.target.user.0))
            .filter_map(|(l, _)| l.target.id.as_deref())
            .collect();
        Some((seen.len(), asked, ids))
    }

    /// The power levels offered by name, highest first.
    pub(super) fn roles(&self) -> Vec<(&'static str, i64)> {
        ROLES
            .into_iter()
            .chain([("Member", self.everyone)])
            .collect()
    }
}

/// How many different people and rooms are in a list.
pub(super) fn totals<'a>(targets: impl Iterator<Item = &'a Target>) -> (usize, usize) {
    let (mut people, mut rooms) = (BTreeSet::new(), BTreeSet::new());
    for target in targets {
        people.insert(target.user.0);
        rooms.insert(target.room.0);
    }
    (people.len(), rooms.len())
}

/// `n` of something, in words.
pub(super) fn counted(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// What follows it where the older messages of a space's rooms could not go
/// along with the invitation.
const NO_IDENTITY: &str =
    ", without older messages: Kyubi found no encryption identity to share them with";

/// What the status bar says once `act` was done to everybody: `done` of
/// them, of `people` people in `rooms` rooms. `asking` says that they had
/// asked to join.
fn done_text(act: Act, asking: bool, people: usize, rooms: usize) -> String {
    let who = counted(people, "person", "people");
    let done = match act {
        Act::Invite if asking => format!("Let in {who}"),
        Act::Remove if asking => format!("Turned down {who}"),
        Act::Invite => format!("Invited {who}"),
        Act::Remove => format!("Removed {who}"),
        Act::Ban => format!("Banned {who}"),
        Act::Unban => format!("Lifted the ban of {who}"),
        Act::SetLevel(_) => format!("Changed the role of {who}"),
    };
    if rooms > 1 {
        format!("{done} in {rooms} rooms")
    } else {
        done
    }
}

/// Why something was not done to someone, in a few words.
pub(super) fn answer_text(answer: Answer) -> String {
    match answer {
        Answer::Ready | Answer::Asks(_) => String::new(),
        Answer::AsksOwn(_) => "Another account of yours".to_owned(),
        Answer::Done => "Done".to_owned(),
        Answer::Refused(refusal) => match refusal {
            Refusal::NotInRoom => "You are not in this room".to_owned(),
            Refusal::Yourself => "This is you".to_owned(),
            Refusal::Creator => "Created the room, so nobody can".to_owned(),
            Refusal::Level(level) => format!("Takes power level {level}"),
            Refusal::Rank => "Has as much power as you".to_owned(),
            Refusal::AboveOwn => "More power than you have".to_owned(),
            Refusal::NotThere => "Not in this room".to_owned(),
            Refusal::AlreadyIn => "In this room already".to_owned(),
            Refusal::IsBanned => "Banned; lift the ban first".to_owned(),
            Refusal::AlreadyBanned => "Banned already".to_owned(),
            Refusal::NotBanned => "Not banned".to_owned(),
            Refusal::Unchanged => "Has this role".to_owned(),
            Refusal::NotAsking => "Does not ask to join any more".to_owned(),
        },
        Answer::Failed(failure) => match failure {
            Failure::UnknownRoom => "You do not have this room",
            Failure::UnknownPerson => "No such person",
            Failure::NoSuchMessage => "The message is not there any more",
            Failure::Unreadable => "The room could not be read",
            Failure::NotAllowed => "The homeserver does not allow it",
            Failure::TooManyTries => "The homeserver wants a longer pause",
            Failure::Refused => "The homeserver could not do it",
            Failure::NotEncrypted => "Not sent: it could not be encrypted",
            Failure::Unclear => "No answer; it may be done",
            Failure::HistoryUnshared => {
                "The invitation with the earlier messages did not go through"
            }
            Failure::ReasonNotSent => "Invited, but the reason could not be sent",
            Failure::ReasonForInvitation => "An invitation is accepted without a reason",
            Failure::ReasonForJoined => "You are in this room already",
            Failure::Stopped => "Not sent",
            Failure::HeldBack(HeldBack::ReadOnly) => "You keep this room read-only",
            Failure::HeldBack(HeldBack::Unread) => {
                "Whether you keep this room read-only could not be read"
            }
            // Of a message; no act of this question is held back for it.
            Failure::HeldBack(
                HeldBack::IdentityBroken
                | HeldBack::VerificationLapsed
                | HeldBack::IdentityUnread
                | HeldBack::IdentityMoved,
            ) => "The room holds back what is encrypted",
        }
        .to_owned(),
    }
}

/// Whether an answer says that the act was carried out.
fn was_done(answer: Answer) -> bool {
    step_of(answer).0 == Item::Done
}

/// How an answer leaves its step of the background task, and why where it
/// was not done, or not all of it.
pub(super) fn step_of(answer: Answer) -> (Item, Option<String>) {
    let item = match answer {
        Answer::Done => Item::Done,
        Answer::Refused(_) => Item::Refused,
        // The room changed since the user agreed: asking again asks this.
        Answer::Ready | Answer::Asks(_) | Answer::AsksOwn(_) => {
            return (Item::Failed, Some("It has a question for you".to_owned()));
        }
        Answer::Failed(failure) => failed_item(failure),
    };
    (item, (answer != Answer::Done).then(|| answer_text(answer)))
}

/// The view model of the open question: nobody by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActingSnap {
    /// The panel it stands in.
    pub panel: u64,
    /// `invite`, `remove`, `ban`, `unban` or `set_level`.
    pub act: &'static str,
    /// The power level a change of role gives.
    pub level: Option<i64>,
    /// `checking`, `asked`, `acting` or `finished`.
    pub stage: &'static str,
    /// Each person in each room, by the interned keys, with the answer's
    /// name once there is one.
    pub listed: Vec<(u64, u64, Option<&'static str>)>,
    /// How many agreeing would act on.
    pub going: usize,
    /// Whether it only shows what would happen.
    pub dry_run: bool,
    /// Whether the rooms of the space are taken in; none where the
    /// question is not about a space.
    pub space_rooms: Option<bool>,
    /// How far back their messages are deleted too, as a time such as `1h`.
    pub delete_past: Option<String>,
    /// Whether the question can have their messages deleted.
    pub offers_delete: bool,
    /// How many characters the reason has.
    pub reason_chars: usize,
    /// What goes with invitations to a space, where the account has rooms
    /// whose older messages can.
    pub ahead: Option<AheadSnap>,
}

/// What the window keeps of the question.
#[derive(Default)]
pub(super) struct ActingUi {
    question: Option<Acting>,
    /// Counts questions and runs, and never starts again.
    count: u64,
    /// Runs whose answers are not all in, for the idle signal.
    pending: usize,
    /// What each account may do in the rooms its panels show, as last read:
    /// for which acts a menu offers.
    rights: HashMap<(usize, RoomKey), Rights>,
}

impl ActingUi {
    pub(super) const fn pending(&self) -> usize {
        self.pending
    }

    /// The account is asked about what an invitation can share.
    pub(super) const fn raise(&mut self) {
        self.pending += 1;
    }

    pub(super) const fn lower(&mut self) {
        self.pending = self.pending.saturating_sub(1);
    }

    /// What goes with the invitations of panel `panel`'s question, while the
    /// user can choose it.
    pub(super) fn ahead_to_choose(&mut self, panel: u64) -> Option<&mut Ahead> {
        self.question(panel)?.ahead_to_choose()?;
        self.question.as_mut()?.ahead.as_mut()
    }

    /// The key context of panel `panel`'s question.
    pub(super) fn key_context(&self, panel: u64) -> &'static str {
        match self.question(panel).and_then(Acting::ahead_to_choose) {
            Some(ahead) if ahead.open => "Acting ahead ahead_rooms",
            Some(_) => "Acting ahead",
            None => "Acting",
        }
    }

    /// The question drawn in panel `panel`.
    pub(super) fn question(&self, panel: u64) -> Option<&Acting> {
        self.question
            .as_ref()
            .filter(|q| q.shown && q.panel == panel)
    }

    /// Forgets the question of a panel that is gone; what was sent for goes
    /// on. `live` lists the open panels' raw IDs.
    pub(super) fn keep(&mut self, live: &[u64]) {
        if self
            .question
            .as_ref()
            .is_some_and(|q| !live.contains(&q.panel))
        {
            self.forget();
        }
    }

    /// Forgets the question and the rights of the removed account
    /// `account`.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.rights.retain(|(a, _), _| *a != account);
        if self.question.as_ref().is_some_and(|q| q.account == account) {
            self.forget();
        }
    }

    fn forget(&mut self) {
        if let Some(question) = self.question.take() {
            question.drop_check();
        }
    }

    fn next(&mut self) -> u64 {
        self.count += 1;
        self.count
    }

    /// The panels the state names, for the workspace walk's check.
    #[cfg(test)]
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![(
            "acting.question",
            self.question.iter().map(|q| q.panel).collect(),
        )]
    }
}

/// Whether `answer` leaves nothing to do about somebody: it is done, or, of
/// an answer to a request, they were let in, turned down or banned by
/// another, or withdrew.
fn is_settled(answers: bool, answer: Option<Answer>) -> bool {
    match answer {
        Some(Answer::Done) => true,
        Some(Answer::Refused(
            Refusal::NotAsking
            | Refusal::NotThere
            | Refusal::AlreadyIn
            | Refusal::IsBanned
            | Refusal::AlreadyBanned,
        )) => answers,
        _ => false,
    }
}

/// A command on people that the account has, for the code that takes its
/// answers.
struct PeopleRun {
    /// The question it came from.
    id: u64,
    run: u64,
    account: usize,
    act: Act,
    /// Whether it only asks what would happen.
    dry: bool,
    answers_requests: bool,
    /// The place of each person in the question's list.
    places: Vec<usize>,
    targets: Vec<Target>,
    come: tokio::sync::mpsc::UnboundedReceiver<(usize, Answer)>,
    /// What the account may do in the rooms, asked along.
    rights: Vec<(RoomKey, tokio::sync::oneshot::Receiver<Option<Rights>>)>,
    /// Since when the messages of whom it put out are deleted after it, and
    /// for what reason.
    after: Option<(Range, Option<Reason>)>,
    /// Whom an earlier run put out, whose messages go too.
    gone: Vec<(Target, Answer)>,
    /// What the user wants of it.
    wish: Stop,
}

impl Workspace {
    /// Acts on people, asking first where the core wants it (D470). The
    /// question opens in the focused panel. For screens and commands alike.
    pub(super) fn act_on_people(
        &mut self,
        wanted: Wanted,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.notify();
        if wanted.targets.is_empty() {
            self.status = Some(StatusLine::refused("Refused: nobody is chosen"));
            return;
        }
        if wanted.answers && wanted.act == Act::Invite && !self.takes_answer(cx) {
            self.status = Some(StatusLine::refused(
                "Refused: the list moved just now; look again, then press",
            ));
            return;
        }
        // One that is under way goes on in the background tasks.
        self.acting.forget();
        // A dry run stays in its composer, to be run without the flag.
        let command = wanted.typed.map(|typed| {
            if wanted.dry {
                typed
            } else {
                self.take_command(typed, window, cx)
            }
        });
        let panel = self.layout.focused_panel().raw();
        let everyone = wanted
            .targets
            .first()
            .and_then(|t| self.rights_of(wanted.account, t.room))
            .map_or(0, |rights| rights.users_default);
        let base = format!("kyubi.panel.{}.{panel}.acting", self.focused_view());
        let reason = reason_field(&base, &wanted.reason, window, cx);
        let number = match wanted.act {
            Act::SetLevel(level) => level.to_string(),
            _ => String::new(),
        };
        let level = one_line(
            ("Power level", "0"),
            format!("{base}.level"),
            &number,
            window,
            cx,
        );
        let typed = cx.subscribe_in(&level, window, |this, field, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::Change) {
                let typed = field.read(cx).value().trim().parse::<i64>().ok();
                this.take_level(typed, w, cx);
            }
        });
        let id = self.acting.next();
        // One person and an act that may need no question: it is tried, and
        // the question is drawn only if one comes back. The core answers for
        // both the same way. Several are drawn from the start, to be counted
        // and stopped.
        // An answer that takes a reason has its question at once: what is
        // typed until the homeserver has said something would be commands of
        // the list (B1412).
        let several = wanted.targets.len() > 1;
        let spaces = if wanted.dry {
            Vec::new()
        } else {
            self.spaces_invited_to(wanted.account, wanted.act, &wanted.targets)
        };
        let people: BTreeSet<u64> = wanted.targets.iter().map(|t| t.user.0).collect();
        let people = people.into_iter().map(UserKey).collect();
        let account = wanted.account;
        let straight = !wanted.choose
            && !wanted.dry
            && (wanted.targets.len() == 1 || wanted.yes)
            // What is deleted for good is never deleted without a question.
            && (wanted.delete.is_none() || wanted.yes)
            && !(wanted.answers && wanted.act != Act::Invite);
        self.acting.question = Some(Acting {
            id,
            panel,
            sidebar: self.active_sidebar(panel).is_some(),
            account: wanted.account,
            act: wanted.act,
            asking: self.all_ask(wanted.account, &wanted.targets),
            // When they came into the space's other rooms, nobody looked.
            space_rooms: match wanted.joined {
                Some(_) => Vec::new(),
                None => self.rooms_under(wanted.account, &wanted.targets),
            },
            with_rooms: false,
            delete: wanted.delete,
            joined: wanted.joined,
            cleaned: false,
            listed: listed(&wanted.targets),
            asked_for: wanted.targets,
            answers: wanted.answers,
            pattern: wanted.pattern,
            yes: wanted.yes,
            dry: wanted.dry,
            unshared: false,
            ahead: None,
            no_identity: false,
            no_level: false,
            stage: Stage::Checking,
            shown: false,
            typed: command,
            run: 0,
            stopper: None,
            task: None,
            reason,
            level,
            everyone,
            scroll: UniformListScrollHandle::new(),
            _typed: typed,
        });
        self.status = None;
        self.notice = None;
        if several || !straight {
            self.show_acting(window, cx);
        }
        if spaces.is_empty() {
            let run = if straight { Run::Straight } else { Run::Ask };
            self.run_acting(run, window, cx);
        } else {
            if !several && straight {
                self.status = Some("Looking at what the invitation can share…".into());
            }
            self.look_ahead((id, straight), account, (spaces, people), window, cx);
        }
    }

    /// The account has said what the invitations of question `id` can share.
    /// Where that is something, the question opens for it, unless a command
    /// came with `--yes`: then all of it goes, and later messages are treated
    /// as the setting says. `straight` says that nothing else needs the
    /// question.
    pub(super) fn looked_ahead(
        &mut self,
        (id, straight): (u64, bool),
        (ahead, no_identity): (Option<Ahead>, bool),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(question) = self.acting.question.as_mut().filter(|q| q.id == id) else {
            return;
        };
        let straight = straight && (question.yes || ahead.is_none());
        question.ahead = ahead;
        question.no_identity = no_identity;
        let hidden = !question.shown;
        if hidden {
            self.status = None;
        }
        self.data_revision += 1;
        cx.notify();
        if hidden && !straight {
            self.show_acting(window, cx);
        }
        let run = if straight { Run::Straight } else { Run::Ask };
        self.run_acting(run, window, cx);
    }

    /// Asks again about those that the background task `task` did not reach,
    /// which leaves the list once the user agrees. What they chose of an
    /// invitation's history (`unshared`) stays chosen.
    pub(super) fn act_on_the_rest(
        &mut self,
        task: u64,
        (wanted, unshared): (Wanted, bool),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.act_on_people(wanted, window, cx);
        if let Some(question) = self.acting.question.as_mut() {
            question.task = Some(task);
            question.unshared = unshared;
        }
    }

    /// Closes the question of panel `panel` while its requests go out, which
    /// they do from the background tasks then.
    pub(super) fn leave_acting(
        &mut self,
        panel: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let question = self.acting.question(panel);
        if question.is_some_and(|q| q.running().is_some()) {
            self.close_acting(window, cx);
        }
    }

    /// Whether each of `targets` asks to join their room, as far as the
    /// window knows.
    fn all_ask(&self, account: usize, targets: &[Target]) -> bool {
        targets
            .iter()
            .all(|t| self.asks_to_join(account, t.room, t.user))
    }

    /// The rooms of the space the targets are in, those nested deeper
    /// included, where they are all in one space.
    fn rooms_under(&self, account: usize, targets: &[Target]) -> Vec<RoomKey> {
        let Some(model) = self.accounts.get(account) else {
            return Vec::new();
        };
        let entry = |room| Self::timeline_entry(model, room);
        let Some(space) = targets
            .first()
            .map(|t| t.room)
            .filter(|room| targets.iter().all(|t| t.room == *room))
            .filter(|room| entry(*room).is_some_and(|e| e.space))
        else {
            return Vec::new();
        };
        self.space_rooms(account, space)
    }

    /// The rooms and spaces the account has joined in `space`, those nested
    /// deeper included.
    pub(super) fn space_rooms(&self, account: usize, space: RoomKey) -> Vec<RoomKey> {
        let Some(model) = self.accounts.get(account) else {
            return Vec::new();
        };
        let entry = |room| Self::timeline_entry(model, room);
        let (mut seen, mut at) = (vec![space.0], 0);
        while let Some(parent) = seen.get(at).copied() {
            at += 1;
            for children in model.space_children.iter().filter(|c| c.space == parent) {
                for child in &children.children {
                    if !seen.contains(child) {
                        seen.push(*child);
                    }
                }
            }
        }
        seen.into_iter()
            .skip(1)
            .map(RoomKey)
            .filter(|room| entry(*room).is_some_and(|e| e.membership == Membership::Joined))
            .collect()
    }

    /// Draws the question and gives it the keys, if its panel has them. The
    /// question of a command may come after an answer of the homeserver: it
    /// leaves the keys to whoever writes on meanwhile, whose `y` would answer
    /// it.
    ///
    /// About people who ask to join it begins in the field for the reason
    /// (D1080, B1412): a reason typed at the buttons answers it by its first
    /// `y` or `n`, and an `a` after that lets in whoever is next in the list.
    fn show_acting(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(question) = self.acting.question.as_ref() else {
            return;
        };
        let panel = question.panel;
        let waits = !question.shown;
        let begins_in_field = waits
            && question.asking
            && match question.act {
                Act::Remove | Act::Ban => true,
                Act::SetLevel(_) | Act::Invite | Act::Unban => false,
            };
        let writes = question
            .typed
            .as_ref()
            .is_some_and(|typed| waits && !self.goes_on(typed, window, cx));
        if let Some(question) = self.acting.question.as_mut() {
            question.shown = true;
        }
        self.data_revision += 1;
        if writes {
            self.notice = Some("The command has a question for you".into());
        } else if self.layout.focused_panel().raw() == panel {
            self.activate_sidebar(panel, false);
            self.sync_focus(window, cx);
            if begins_in_field {
                self.focus_acting_field(window, cx);
            }
        }
        cx.notify();
    }

    /// Hands the list to the account: to say what would happen, or to do it.
    /// What was done already is left out.
    fn run_acting(&mut self, how: Run, window: &mut Window, cx: &mut Context<'_, Self>) {
        let run = self.acting.next();
        let dry = how == Run::Ask;
        let Some(question) = self.acting.question.as_ref() else {
            return;
        };
        question.drop_check();
        // Only what the question on screen said, or `--yes`.
        let deletes = match how {
            Run::Ask => false,
            Run::Straight => question.yes,
            Run::Agreed => self.offers_delete(question),
        };
        // Whether their messages can be deleted too is said with the rest.
        let mut rights = Vec::new();
        if matches!(question.act, Act::Remove | Act::Ban) {
            let rooms: BTreeSet<u64> = question.listed.iter().map(|l| l.target.room.0).collect();
            let asked = rooms.into_iter().map(RoomKey);
            rights.extend(
                asked.filter_map(|room| Some((room, self.ask_rights(question.account, room)?))),
            );
        }
        let Some(question) = self.acting.question.as_mut() else {
            return;
        };
        let places: Vec<usize> = question
            .listed
            .iter()
            .enumerate()
            .filter(|(_, l)| match l.answer {
                Some(Answer::Done) => false,
                // Nobody was asked about in a run without a question.
                answer => dry || answer.is_none() || l.goes(),
            })
            .map(|(at, _)| at)
            .collect();
        // Going on agrees to what the question said of an account of the
        // user's own. What a run only asks starts anew.
        for listed in &mut question.listed {
            listed.own = if dry {
                None
            } else {
                listed.own_asked().or(listed.own)
            };
        }
        let pairs = places
            .iter()
            .filter_map(|at| question.listed.get(*at))
            .map(|l| Pair {
                room: l.target.room,
                user: l.target.user,
                agreed: match l.answer {
                    Some(Answer::Asks(asked)) if !dry => Some(asked),
                    _ => None,
                },
                own: l.own,
            })
            .collect();
        let reason = typed(&question.reason, cx);
        let (pattern, before) = (question.pattern, question.task);
        let unshared = question.unshared;
        // What an earlier run did not do and this one does not try stays on
        // the list with it.
        let others: Vec<(Target, Answer)> = question
            .listed
            .iter()
            .enumerate()
            .filter(|(at, _)| !places.contains(at))
            .filter_map(|(_, l)| Some((l.target.clone(), l.answer?)))
            .collect();
        // The span counts from the moment of the agreement.
        let range = question
            .delete
            .as_deref()
            .filter(|_| deletes)
            .and_then(|past| cleaning::past(past).ok());
        let mut gone = Vec::new();
        if range.is_some() && !question.cleaned {
            let over = |answer| matches!(answer, Answer::Done | Answer::Refused(_));
            gone.extend(others.iter().filter(|(_, answer)| over(*answer)).cloned());
        }
        let batch = Batch {
            act: question.act,
            pairs,
            reason: reason.clone(),
            answers: question.answers,
            pattern: question.pattern,
            yes: question.yes,
            unshared,
            ahead: question
                .ahead()
                .filter(|_| !dry)
                .map_or_else(Vec::new, Ahead::choices),
        };
        let (ready, stop) = Ready::new();
        let wish = stop.clone();
        let (answers, come) = tokio::sync::mpsc::unbounded_channel();
        let command = Command::Moderation(if dry {
            ModerationCommand::Plan {
                batch,
                stop,
                answers,
            }
        } else {
            ModerationCommand::Act {
                batch,
                stop,
                answers,
            }
        });
        question.run = run;
        question.stage = if dry { Stage::Checking } else { Stage::Acting };
        for at in &places {
            if let Some(listed) = question.listed.get_mut(*at) {
                listed.answer = None;
            }
        }
        let (id, act, account) = (question.id, question.act, question.account);
        let answers_requests = question.answers;
        let targets: Vec<Target> = places
            .iter()
            .filter_map(|at| question.listed.get(*at).map(|l| l.target.clone()))
            .collect();
        let sent = self
            .accounts
            .get(account)
            .filter(|m| !m.removed)
            .is_some_and(|m| m.handle.command(command).is_ok());
        self.data_revision += 1;
        cx.notify();
        if !sent {
            self.acting.question = None;
            self.status = Some(StatusLine::refused("Refused: the account is not connected"));
            self.sync_focus(window, cx);
            return;
        }
        self.acting.pending += 1;
        let people = PeopleRun {
            id,
            run,
            account,
            act,
            dry,
            answers_requests,
            places,
            targets,
            come,
            rights,
            after: range.map(|range| (range, reason.clone())),
            gone,
            wish,
        };
        if dry {
            if let Some(question) = self.acting.question.as_mut() {
                question.stopper = Some(ready.for_a_check());
            }
            cx.spawn_in(window, async move |this, cx| {
                Self::follow_people(None, this, people, cx).await;
            })
            .detach();
            return;
        }
        let what = What::People {
            act,
            reason,
            pattern,
            unshared,
            answers: answers_requests,
        };
        // What is asked about again is this task's from here on.
        let mut left = Vec::new();
        if let Some(before) = before {
            left = self.people_left(before);
            self.drop_task(before, cx);
        }
        let others: Vec<_> = others
            .into_iter()
            .filter(|(target, _)| left.contains(&(target.room, target.user)))
            .collect();
        let asked = people.targets.len();
        let steps = people
            .targets
            .iter()
            .chain(others.iter().map(|(target, _)| target));
        let job = Job {
            account: Some(account),
            what,
            steps: steps.cloned().map(About::Person).collect(),
            ready,
        };
        let task = self.run_job_in(job, window, cx, async move |doing, this, cx| {
            Self::follow_people(Some(doing), this, people, cx).await;
        });
        for (at, (_, answer)) in others.into_iter().enumerate() {
            let (item, why) = step_of(answer);
            self.task_heard(task, asked + at, item, why, cx);
        }
        if let Some(question) = self.acting.question.as_mut() {
            question.task = Some(task);
        }
    }

    /// Takes the answers to `people`, which is a job where there is `doing`
    /// and a check otherwise, and says how it ended.
    async fn follow_people(
        mut doing: Option<&mut Doing>,
        this: WeakEntity<Self>,
        people: PeopleRun,
        cx: &mut AsyncWindowContext,
    ) {
        let PeopleRun {
            id,
            run,
            account,
            act,
            dry,
            answers_requests,
            places,
            targets,
            mut come,
            rights,
            after,
            gone,
            wish,
        } = people;
        let mut told: Vec<Option<Answer>> = vec![None; targets.len()];
        while let Some(new) = next_answers(doing.as_deref_mut(), &mut come, cx).await {
            for (at, answer) in &new {
                if let Some(slot) = told.get_mut(*at) {
                    *slot = Some(*answer);
                }
            }
            let _updated = this.update(cx, |this, cx| {
                this.acting_answers(id, run, &places, &new);
                if let Some(doing) = &doing {
                    for (at, answer) in &new {
                        doing.heard(this, *at, step_of(*answer), cx);
                    }
                }
                cx.notify();
            });
        }
        let mut read = Vec::with_capacity(rights.len());
        for (room, answer) in rights {
            if let Ok(rights) = answer.await {
                read.push((room, rights));
            }
        }
        let _updated = this.in_place(cx, |this, window, cx| {
            this.acting.pending = this.acting.pending.saturating_sub(1);
            for (room, rights) in read {
                this.keep_rights((account, room), rights);
            }
            if let Some(doing) = &doing {
                doing.over(this, cx);
            }
            // Whoever stops the act stops what was to follow it.
            let stopped = wish.cancelled();
            let kept = after.is_some() && stopped;
            if !dry {
                let done = targets
                    .iter()
                    .zip(&told)
                    .filter(|(_, answer)| is_settled(answers_requests, **answer))
                    .map(|(target, _)| (target.room, target.user));
                this.requests_answered(account, &done.collect::<Vec<_>>());
                this.reread_members(account, answers_requests, &targets, &told, cx);
                if let Some((range, reason)) = after.filter(|_| !stopped) {
                    let acted = targets
                        .iter()
                        .zip(&told)
                        .map(|(target, answer)| (target, *answer))
                        .chain(gone.iter().map(|(target, answer)| (target, Some(*answer))));
                    let wanted = CleanUp::new((account, act), acted, range, reason);
                    let cleaned = this.clean_up(wanted, wish.asked(), window, cx);
                    if let Some(question) = this.acting.question.as_mut()
                        && question.id == id
                    {
                        question.cleaned |= cleaned;
                    }
                }
            }
            if this
                .acting
                .question
                .as_ref()
                .is_some_and(|q| q.id == id && q.run == run)
            {
                this.acting_over(dry, &places, window, cx);
                if kept {
                    this.status = Some(StatusLine::failed("Stopped: no message is deleted"));
                }
            } else if !dry {
                this.acting_over_unseen(act, (&targets, &told), kept);
            }
            this.data_revision += 1;
            cx.notify();
        });
    }

    /// Takes answers of run `run` of question `id`.
    fn acting_answers(&mut self, id: u64, run: u64, places: &[usize], new: &[(usize, Answer)]) {
        let Some(question) = self
            .acting
            .question
            .as_mut()
            .filter(|q| q.id == id && q.run == run)
        else {
            return;
        };
        for (at, answer) in new {
            if let Some(listed) = places.get(*at).and_then(|at| question.listed.get_mut(*at)) {
                listed.answer = Some(*answer);
            }
        }
        self.data_revision += 1;
    }

    /// Has the member lists that are open of the rooms something was done in
    /// read again, whole. The account's sync tells of a change too, but where
    /// many come at once it leaves some out (B410).
    fn reread_members(
        &mut self,
        account: usize,
        answers: bool,
        targets: &[Target],
        told: &[Option<Answer>],
        cx: &mut Context<'_, Self>,
    ) {
        let rooms: BTreeSet<u64> = targets
            .iter()
            .zip(told)
            .filter(|(_, answer)| answer.is_some_and(was_done) || is_settled(answers, **answer))
            .map(|(target, _)| target.room.0)
            .collect();
        for room in rooms {
            self.reread_open_list(account, RoomKey(room), cx);
        }
    }

    /// The question's run over those at `went` is over: it waits for the
    /// user, says what went wrong, or closes because all that could be done
    /// is. Whom the core refused before the user agreed was listed then.
    fn acting_over(
        &mut self,
        dry: bool,
        went: &[usize],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(question) = self.acting.question.as_mut() else {
            return;
        };
        question.stopper = None;
        let task = question.task.and_then(|task| self.tasks.task(task));
        for (at, place) in went.iter().enumerate() {
            // The account stopped before it answered for this one.
            let unsent = task.and_then(|t| t.step(at)) == Some(Item::NotSent);
            if let Some(listed) = question.listed.get_mut(*place) {
                listed.answer.get_or_insert(Answer::Failed(if dry {
                    Failure::Unreadable
                } else if unsent {
                    Failure::Stopped
                } else {
                    Failure::Unclear
                }));
            }
        }
        let asks = question
            .listed
            .iter()
            .any(|l| matches!(l.answer, Some(Answer::Asks(_) | Answer::AsksOwn(_))));
        // The question speaks of what each person is now, as the core judged
        // it, and not of what the list said: somebody who has joined
        // meanwhile would be removed, not turned down.
        let knocks = |l: &Listed| match l.answer {
            Some(Answer::Asks(q)) => Some(q.membership == Some(Membership::Knocked)),
            _ => None,
        };
        if question.listed.iter().any(|l| knocks(l) == Some(false)) {
            question.asking = false;
        } else if question.listed.iter().all(|l| knocks(l) == Some(true)) {
            question.asking = true;
        }
        question.stage = if dry || asks {
            Stage::Asked
        } else {
            Stage::Finished
        };
        if question.stage == Stage::Finished {
            let done = |l: &&Listed| l.answer == Some(Answer::Done);
            let mut all = went.iter().filter_map(|at| question.listed.get(*at));
            if all.all(|l| done(&l)) {
                let (people, rooms) =
                    totals(question.listed.iter().filter(done).map(|l| &l.target));
                let mut text = done_text(question.act, question.asking, people, rooms);
                if question.no_identity {
                    text.push_str(NO_IDENTITY);
                }
                self.notice = Some(text.into());
                self.close_acting(window, cx);
                return;
            }
            if !question.shown
                && !question.can_unshare()
                && let [only] = question.listed.as_slice()
                && let Some(answer) = only.answer
            {
                let text = answer_text(answer);
                self.status = Some(match answer {
                    Answer::Failed(_) => StatusLine::failed(text),
                    _ => StatusLine::refused(format!("Refused: {}", lowered(&text))),
                });
                self.close_acting(window, cx);
                return;
            }
        }
        if !question.shown {
            self.show_acting(window, cx);
        }
    }

    /// What the status bar says of a run whose question is gone. `kept` is
    /// that messages were to be deleted after it, and that it was stopped.
    fn acting_over_unseen(
        &mut self,
        act: Act,
        (targets, told): (&[Target], &[Option<Answer>]),
        kept: bool,
    ) {
        let done: Vec<&Target> = targets
            .iter()
            .zip(told)
            .filter(|(_, answer)| answer.is_some_and(was_done))
            .map(|(target, _)| target)
            .collect();
        // What a cancel left out is not a failure of its own.
        let unsent = Some(Answer::Failed(Failure::Stopped));
        let unsent = told.iter().filter(|answer| **answer == unsent).count();
        let missed = targets.len() - done.len() - unsent;
        let unsaid = Some(Answer::Failed(Failure::ReasonNotSent));
        let unsaid = told.iter().filter(|answer| **answer == unsaid).count();
        let (people, rooms) = totals(done.into_iter());
        let mut text = done_text(act, false, people, rooms);
        if missed > 0 {
            let _ok = write!(text, "; {missed} not done");
        }
        if unsent > 0 {
            let _ok = write!(text, "; {unsent} not sent");
        }
        if unsaid > 0 {
            let _ok = write!(text, "; the reason was not sent to {unsaid}");
        }
        if kept {
            text.push_str("; no message is deleted");
        }
        if missed + unsent + unsaid == 0 && !kept {
            self.notice = Some(text.into());
        } else {
            self.status = Some(StatusLine::failed(text));
        }
    }

    /// Closes the question and gives the keys back to where they were.
    fn close_acting(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(question) = self.acting.question.take() else {
            return;
        };
        question.drop_check();
        self.data_revision += 1;
        if question.typed.is_some() {
            if question.shown {
                self.keys_to_composer(question.panel, window, cx);
            }
        } else if question.shown && self.layout.focused_panel().raw() == question.panel {
            self.activate_sidebar(question.panel, question.sidebar);
            self.sync_focus(window, cx);
        }
        cx.notify();
    }

    /// The question of the focused panel, or the status line says there is
    /// none.
    fn focused_acting(&mut self, cx: &mut Context<'_, Self>) -> Option<&mut Acting> {
        let panel = self.layout.focused_panel().raw();
        if self.acting.question(panel).is_none() {
            self.status = Some(StatusLine::refused("Refused: no question is waiting"));
            cx.notify();
            return None;
        }
        self.acting.question.as_mut()
    }

    /// `moderate::Confirm`.
    fn confirm_acting(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.focused_acting(cx).is_none() {
            return;
        }
        let only = self.acting.question.as_ref();
        if let Some(wanted) = only.and_then(|question| self.cleans_only(question, cx)) {
            self.close_acting(window, cx);
            self.clean_up(wanted, false, window, cx);
            return;
        }
        let Some(question) = self.acting.question.as_ref() else {
            return;
        };
        match question.stage {
            Stage::Asked if question.dry => self.close_acting(window, cx),
            Stage::Asked if question.going() > 0 => {
                // The field goes while requests are out, and the keys with
                // it: `escape` stops them from the buttons.
                self.sync_focus(window, cx);
                self.run_acting(Run::Agreed, window, cx);
            }
            Stage::Finished if question.retries() => self.run_acting(Run::Ask, window, cx),
            Stage::Checking | Stage::Acting => {
                self.status = Some(StatusLine::refused(
                    "Refused: the homeserver has not answered yet",
                ));
                cx.notify();
            }
            Stage::Asked | Stage::Finished => {
                self.status = Some(StatusLine::refused(if question.no_level {
                    "Refused: this is no power level"
                } else {
                    "Refused: there is nothing to do here"
                }));
                cx.notify();
            }
        }
    }

    /// `moderate::WithoutHistory`: asks again about those whose invitation
    /// did not go through, now without the room's history.
    fn invite_without_history(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(question) = self.focused_acting(cx) else {
            return;
        };
        if question.can_unshare() {
            question.unshared = true;
            self.run_acting(Run::Ask, window, cx);
        } else {
            self.status = Some(StatusLine::refused(
                "Refused: no invitation failed over the earlier messages",
            ));
            cx.notify();
        }
    }

    /// `moderate::Cancel`.
    fn cancel_acting(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        let Some(question) = self.acting.question(panel) else {
            return;
        };
        if let Some(task) = question.running() {
            self.end_task(task, cx);
        } else {
            self.close_acting(window, cx);
        }
    }

    /// `moderate::FocusField`.
    fn focus_acting_field(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(question) = self.focused_acting(cx) else {
            return;
        };
        let field = match question.act {
            Act::SetLevel(_) => question.level.clone(),
            Act::Invite | Act::Remove | Act::Ban | Act::Unban => question.reason.clone(),
        };
        let handle = field.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    /// `moderate::NextRole` and `PrevRole`: over the named roles, highest
    /// first.
    fn step_role(&mut self, step: Step, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(question) = self.focused_acting(cx) else {
            return;
        };
        let Act::SetLevel(level) = question.act else {
            return;
        };
        let roles = question.roles();
        let at = roles.iter().position(|(_, l)| *l == level);
        let to = move_in(at, roles.len(), step).and_then(|i| roles.get(i).copied());
        if let Some((_, level)) = to {
            self.set_acting_level(level, window, cx);
        }
    }

    /// `moderate::SetLevel`: writes the level into the field, whose change
    /// has it checked.
    fn set_acting_level(&mut self, level: i64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(question) = self.focused_acting(cx) else {
            return;
        };
        if !matches!(question.act, Act::SetLevel(_)) {
            self.status = Some(StatusLine::refused("Refused: this question gives no role"));
            cx.notify();
            return;
        }
        let field = question.level.clone();
        field.update(cx, |state, cx| {
            state.set_value(level.to_string(), window, cx);
        });
        self.take_level(Some(level), window, cx);
    }

    /// Has the account say what giving `level` would do. `None` is a text
    /// that is no level: nothing can be agreed to until there is one.
    fn take_level(&mut self, level: Option<i64>, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(question) = self.acting.question.as_mut() else {
            return;
        };
        question.no_level = level.is_none();
        cx.notify();
        let Some(level) = level else {
            return;
        };
        let new = Act::SetLevel(level);
        if matches!(question.act, Act::SetLevel(_))
            && question.act != new
            && question.stage != Stage::Acting
        {
            question.act = new;
            self.run_acting(Run::Ask, window, cx);
        }
    }

    /// `moderate::ToggleSpaceRooms`.
    fn toggle_space_rooms(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(question) = self.focused_acting(cx) else {
            return;
        };
        if question.space_rooms.is_empty() || question.stage == Stage::Acting {
            self.status = Some(StatusLine::refused(
                "Refused: this question has no rooms of a space to take in",
            ));
            cx.notify();
            return;
        }
        question.with_rooms = !question.with_rooms;
        let mut targets = question.asked_for.clone();
        if question.with_rooms {
            for room in &question.space_rooms {
                targets.extend(question.asked_for.iter().map(|target| Target {
                    room: *room,
                    ..target.clone()
                }));
            }
        }
        question.listed = listed(&targets);
        self.run_acting(Run::Ask, window, cx);
    }

    /// Whether the act of the question can take their messages along: it puts
    /// somebody out who did not only ask to join, and the account may delete
    /// what others wrote in one of its rooms.
    pub(super) fn can_delete(&self, question: &Acting) -> bool {
        let may = question.listed.iter().map(|listed| {
            self.rights_of(question.account, listed.target.room)
                .is_some_and(|rights| rights.deletes)
        });
        offers_to_delete(question.act, question.asking, &may.collect::<Vec<_>>())
    }

    /// Whether the open question has the choice to delete their messages
    /// too.
    pub(super) fn offers_delete(&self, question: &Acting) -> bool {
        !question.dry
            && matches!(question.stage, Stage::Checking | Stage::Asked)
            && self.can_delete(question)
    }

    /// Whose messages agreeing deletes, and since when, where nobody on the
    /// list is there to be put out any more.
    pub(super) fn cleans_only(&self, question: &Acting, cx: &gpui::App) -> Option<CleanUp> {
        let past = question.delete.as_deref().filter(|_| !question.cleaned)?;
        if question.stage != Stage::Asked || question.going() > 0 || !self.offers_delete(question) {
            return None;
        }
        let acted = question.listed.iter().map(|l| (&l.target, l.answer));
        let (who, range) = ((question.account, question.act), cleaning::past(past).ok()?);
        let wanted = CleanUp::new(who, acted, range, typed(&question.reason, cx));
        (wanted.people() > 0).then_some(wanted)
    }

    /// `moderate::SetDelete`.
    fn set_delete(&mut self, past: Option<&str>, cx: &mut Context<'_, Self>) {
        if self.focused_acting(cx).is_none() {
            return;
        }
        let question = self.acting.question.as_ref();
        if !question.is_some_and(|question| self.offers_delete(question)) {
            return self.refuse(
                "Refused: this question has no messages of theirs to delete",
                cx,
            );
        }
        let past = past.map(str::trim);
        if let Some(Err(why)) = past.map(cleaning::past) {
            return self.refuse(format!("Refused: this {why}"), cx);
        }
        if let Some(question) = self.acting.question.as_mut() {
            question.delete = past.map(str::to_owned);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `moderate::NextDelete` and `PrevDelete`.
    fn step_delete(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let Some(question) = self.focused_acting(cx) else {
            return;
        };
        let spans = cleaning::spans(question.delete.as_deref());
        let at = spans
            .iter()
            .position(|span| span.past == question.delete.as_deref());
        let to = move_in(at, spans.len(), step).and_then(|at| spans.get(at));
        let past = to.and_then(|span| span.past).map(str::to_owned);
        self.set_delete(past.as_deref(), cx);
    }

    /// What `account` may do in `room`, as last read.
    pub(super) fn rights_of(&self, account: usize, room: RoomKey) -> Option<Rights> {
        self.acting.rights.get(&(account, room)).copied()
    }

    /// Keeps what an account may do in a room, or that it is not known.
    pub(super) fn keep_rights(&mut self, at: (usize, RoomKey), rights: Option<Rights>) {
        match rights {
            Some(rights) => self.acting.rights.insert(at, rights),
            None => self.acting.rights.remove(&at),
        };
        // The bar over the messages offers acts on their senders by it.
        self.count_messages_in(at.0, at.1);
    }

    /// Asks the account's store what `account` may do in `room`; none where
    /// it is not connected. Nothing is sent.
    fn ask_rights(
        &self,
        account: usize,
        room: RoomKey,
    ) -> Option<tokio::sync::oneshot::Receiver<Option<Rights>>> {
        let (done, answer) = tokio::sync::oneshot::channel();
        let command = Command::Moderation(ModerationCommand::Rights { room, done });
        self.sent_to(account, command).then_some(answer)
    }

    /// Reads what `account` may do in `room`, for the menus that offer acts.
    pub(super) fn read_rights(
        &mut self,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(answer) = self.ask_rights(account, room) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            if let Ok(rights) = answer.await {
                let _updated = this.update(cx, |this, cx| {
                    this.keep_rights((account, room), rights);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// The view name of the focused panel, for accessibility IDs.
    pub(super) fn focused_view(&self) -> &'static str {
        self.panel_view_name(self.layout.focused_panel())
    }

    /// The open question, for the snapshot.
    pub(super) fn acting_snap(&self, cx: &gpui::App) -> Option<ActingSnap> {
        let q = self.acting.question.as_ref().filter(|q| q.shown)?;
        Some(ActingSnap {
            panel: q.panel,
            act: act_name(q.act),
            level: match q.act {
                Act::SetLevel(level) => Some(level),
                _ => None,
            },
            stage: q.stage.name(),
            listed: q
                .listed
                .iter()
                .map(|l| {
                    let answer = l.answer.map(Answer::name);
                    (l.target.room.0, l.target.user.0, answer)
                })
                .collect(),
            going: q.going(),
            dry_run: q.dry,
            space_rooms: (!q.space_rooms.is_empty()).then_some(q.with_rooms),
            delete_past: q.delete.clone(),
            offers_delete: self.offers_delete(q),
            reason_chars: q.reason.read(cx).value().chars().count(),
            ahead: q.ahead().map(Ahead::snap),
        })
    }

    /// The (account, room) an act on a room is about: the room of the
    /// focused panel, or in the navigator the selected room, or the space
    /// it shows where none is selected.
    pub(super) fn room_acted_on(&self) -> Option<(usize, RoomKey)> {
        let panel = self.layout.focused_panel();
        if self.panel_kind(panel) != PanelKind::View(ViewKind::Navigator) {
            return self.panel_room(panel);
        }
        let account = self.nav.account;
        if let Some(row) = self.nav_rows().get(self.nav.selection) {
            return Some((account, row.room));
        }
        match self.nav.tab {
            kyubi_matrix::account::actor::Tab::Space(space) => Some((account, space)),
            _ => None,
        }
    }

    /// The reason field of the open question, for a view test.
    #[cfg(test)]
    pub(super) fn acting_reason(&self) -> Option<Entity<InputState>> {
        self.acting.question.as_ref().map(|q| q.reason.clone())
    }
}

/// A list nobody has answered for yet.
fn listed(targets: &[Target]) -> Vec<Listed> {
    targets
        .iter()
        .map(|target| Listed {
            target: target.clone(),
            answer: None,
            own: None,
        })
        .collect()
}

/// `text` with its first letter small, to follow a colon.
pub(super) fn lowered(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_lowercase().chain(chars).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(room: u64, user: u64) -> Target {
        Target {
            room: RoomKey(room),
            user: UserKey(user),
            name: None,
            id: None,
        }
    }

    /// People are counted once, however many rooms they are in.
    #[test]
    fn a_list_is_counted_by_people_and_by_rooms() {
        let list = [target(1, 1), target(2, 1), target(1, 2)];
        assert_eq!(totals(list.iter()), (2, 2));
        assert_eq!(
            done_text(Act::Ban, true, 2, 2),
            "Banned 2 people in 2 rooms"
        );
        assert_eq!(done_text(Act::Remove, false, 1, 1), "Removed 1 person");
        assert_eq!(done_text(Act::Remove, true, 1, 1), "Turned down 1 person");
        assert_eq!(done_text(Act::Invite, true, 2, 1), "Let in 2 people");
    }

    /// A role is called by its name only where the level is that role's own;
    /// the exact level is always said beside it (D443).
    #[test]
    fn a_level_without_a_name_is_said_as_its_number() {
        use MemberRole::{Administrator, Creator, Moderator, User};
        let words = |role, power, everyone| {
            let words = role_words(role, power, everyone);
            (words.short, words.exact, words.leads)
        };
        for (role, level, everyone, short, exact, leads) in [
            (
                Administrator,
                100,
                0,
                "Admin",
                "Admin, power level 100",
                true,
            ),
            (Administrator, 101, 0, "Power 101", "Power level 101", true),
            (
                Moderator,
                50,
                0,
                "Moderator",
                "Moderator, power level 50",
                true,
            ),
            (Moderator, 75, 0, "Power 75", "Power level 75", true),
            (User, 30, 0, "Power 30", "Power level 30", false),
            (User, 0, 0, "Member", "Member, power level 0", false),
            (User, -1, 0, "Power -1", "Power level -1", false),
            (User, 10, 10, "Member", "Member, power level 10", false),
        ] {
            let expected = (short.to_owned(), exact.to_owned(), leads);
            assert_eq!(words(role, Power::Level(level), everyone), expected);
        }
        let creator = ("Creator".to_owned(), "Creator".to_owned(), true);
        assert_eq!(words(Creator, Power::Creator, 0), creator);
    }

    #[test]
    fn a_refusal_follows_its_colon() {
        assert_eq!(lowered("Not banned"), "not banned");
        assert_eq!(lowered(""), "");
    }
}
