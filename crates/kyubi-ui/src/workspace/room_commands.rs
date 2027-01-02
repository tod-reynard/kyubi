// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `/join`, `/knock`, `/leave`, `/topic`, `/roomname` and `/msg`
//! ([D461](../../../../docs/architecture.md#decision-records)).
//!
//! A command names rooms and one account, the panel's, acts on them, one
//! request after the other. What is about several rooms, and every leave,
//! first shows one question that lists the rooms; it acts on that list
//! alone. A leave is asked through the account's actor twice: once
//! unconfirmed, which sends nothing and tells what would be lost (JL-7), and
//! once the user agreed. A new topic or name goes through the one checked path
//! of the Manage view (D470), asked first in the same way where it is about
//! several rooms. `rooms::Cancel` closes the question, or stops what
//! has not been sent for. What was agreed to is a background task
//! (`tasks.rs`, D680), which goes on when the question or its panel closes.
//!
//! `/join` and `/leave` take a reason behind `--reason`, never as plain text
//! behind the rooms, where a mistyped room would be told to everyone in the
//! others (D463). The question shows it in its field, to be read again or
//! changed.
//!
//! A room's name is other people's text and is drawn as such. An address is
//! drawn and is in no label, snapshot or log (D92).

use std::cell::Cell;
use std::fmt::Write as _;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, Entity, FontWeight, InteractiveElement, IntoElement as _,
    ParentElement as _, Role, ScrollHandle, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div,
};
use gpui_base::input::InputState;
use kyubi_core::ids::MatrixUri;
use kyubi_core::moderation::EditRefusal;
use kyubi_core::navigator::Step as NavStep;
use kyubi_core::tasks::Item;
use kyubi_core::ticks::{Step as TickStep, Ticks};
use kyubi_feature_api::command_line::{Named, Parsed};
use kyubi_matrix::account::actor::{AccountHandle, Command};
use kyubi_matrix::account::knocking::Place;
use kyubi_matrix::account::links::{LinkCommand, LinkError, LinkOutcome, LinkTarget, link_reply};
use kyubi_matrix::account::membership::{
    ChangeMembership, MembershipAsk, MembershipChange, MembershipError, MembershipOutcome,
    membership_reply,
};
use kyubi_matrix::account::mentions::{DraftText, MentionTo};
use kyubi_matrix::account::moderation::{Failure, ModerationCommand, Stop, Way};
use kyubi_matrix::account::room_admin::{EditAnswer, RoomChange, RoomEdit};
use kyubi_matrix::account::rows::{RoomKey, UserKey};
use kyubi_matrix::reason::Reason;

use super::command_line::sentence;
use super::command_table::{CLEAR, DRY_RUN, REASON, RoomCommand, VIA, YES};
use super::create_join::{Arriving, address_link};
use super::focused_row::MessagePanel;
use super::knocking::{From, Wish};
use super::link_opener::{LINK_WAITS, LinkAsk};
use super::membership_view::warnings;
use super::navigator_view::id_text;
use super::questions::Answer;
use super::reason_field::{chars, reason_field, typed};
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::tasks::job::{Job, Ready, unlisted};
use super::tasks::{About, What, failed_item};
use super::tick::{RowTick, TICK_MARGIN, TickPlace};
use super::typed_in::TypedIn;
use super::{Workspace, id_draw};
use crate::a11y::Pressable as _;
use crate::live_region;
use crate::theme::{RADIUS_SMALL, fonts, scaled};

/// Said where a carried message came to a composer that edits a message.
const BEHIND_EDIT: &str =
    "Your message waits behind the edit here: send or cancel the edit to go on with it";

/// The question's actions (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold integers"
    )]

    gpui::actions!(
        rooms,
        [
            /// Join or leave the rooms the open question lists.
            Confirm,
            /// Close the question and do nothing; while requests go out,
            /// stop the rest.
            Cancel,
            /// Go to the next room the question lists.
            SelectNext,
            /// Go to the previous room the question lists.
            SelectPrev,
            /// Leave the room the keys are on out of the question, or take
            /// it back in.
            Mark,
        ]
    );

    /// Leave a room of the open question out, or take it back in: what a
    /// click on its box does.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = rooms)]
    pub struct MarkRoom {
        /// The room's place in the question, from 1.
        pub room: usize,
    }
}

/// Listens to the actions above on the workspace's root.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &mut Context<'_, Workspace>) -> E {
    root.on_action(cx.listener(|this, _: &actions::Confirm, w, cx| {
        this.confirm_rooms(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Cancel, w, cx| {
        this.cancel_rooms(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::SelectNext, _, cx| {
        this.step_in_rooms(NavStep::Next, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::SelectPrev, _, cx| {
        this.step_in_rooms(NavStep::Prev, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Mark, _, cx| {
        this.tick_asked_room(None, cx);
    }))
    .on_action(cx.listener(|this, a: &actions::MarkRoom, _, cx| {
        this.tick_asked_room(Some(a.room), cx);
    }))
}

/// What is done to the rooms of a question.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Act {
    Join,
    Leave,
    /// Changes the topic, or takes it away.
    Topic(String),
    /// Changes the name, or takes it away.
    Name(String),
}

impl Act {
    /// The change of a room's settings it stands for.
    fn edit(&self) -> Option<RoomEdit> {
        match self {
            Self::Join | Self::Leave => None,
            Self::Topic(topic) => Some(RoomEdit::Topic(topic.clone())),
            Self::Name(name) => Some(RoomEdit::Name(name.clone())),
        }
    }

    const fn name(&self) -> &'static str {
        match self {
            Self::Join => "join",
            Self::Leave => "leave",
            Self::Topic(_) => "topic",
            Self::Name(_) => "name",
        }
    }
}

/// A room of a question.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Which {
    /// One the account has.
    Room(RoomKey),
    /// One it may not have, by the link that names it and the address as it
    /// was typed.
    Link { href: String, address: String },
}

/// How a room of a question fares.
#[derive(Clone, PartialEq, Eq)]
enum Fate {
    /// Nothing was asked yet.
    Listed,
    /// The account can leave it, and this is lost.
    Warned(Vec<(&'static str, &'static str)>),
    /// A request is out.
    Sent,
    Done,
    /// It was not done, and why.
    Failed(String),
}

impl Fate {
    const fn name(&self) -> &'static str {
        match self {
            Self::Listed => "listed",
            Self::Warned(_) => "warned",
            Self::Sent => "sent",
            Self::Done => "done",
            Self::Failed(_) => "failed",
        }
    }
}

/// How far a question has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// The account is asked what leaving would lose.
    Checking,
    /// It waits for the user.
    Asked,
    /// Requests go out.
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

/// The open question about rooms.
struct Question {
    /// Which of the window's questions it is, so that an answer never
    /// reaches a later one.
    id: u64,
    /// The panel it is drawn in, by its `PanelId`.
    panel: u64,
    account: usize,
    act: Act,
    /// It only shows what would happen.
    dry: bool,
    rooms: Vec<(Which, Fate)>,
    /// The rooms agreeing is about, by their places: every one until the
    /// user leaves some out.
    ticks: Ticks,
    /// The place of the room the keys are on.
    at: usize,
    /// Whether it is about what is ticked in the navigator, which loses its
    /// ticks once the user agrees.
    from_ticks: bool,
    /// The field for a reason, of a question whose requests take one.
    reason: Option<Entity<InputState>>,
    stage: Stage,
    /// Set to ask nothing more about what leaving would lose.
    stopped: Rc<Cell<bool>>,
    /// The background task it became, or the one it asks about again.
    task: Option<u64>,
}

impl Question {
    /// Whether agreeing would do something.
    fn goes(&self) -> bool {
        let mut rooms = self.rooms.iter().enumerate();
        rooms.any(|(n, (_, fate))| self.takes(n) && !matches!(fate, Fate::Failed(_)))
    }

    /// The places of its rooms, which the ticks are by.
    fn places(&self) -> Vec<u64> {
        (0..self.rooms.len()).map(place).collect()
    }

    /// Whether agreeing is about the room at place `n` too.
    fn takes(&self, n: usize) -> bool {
        self.ticks.is_ticked(place(n))
    }

    /// Whether rooms can be left out of it: it waits for the user, would do
    /// something, and is about several.
    fn offers_ticks(&self) -> bool {
        let waits = matches!(self.stage, Stage::Checking | Stage::Asked);
        waits && !self.dry && self.rooms.len() > 1
    }

    /// How many rooms it is about.
    fn count(&self) -> usize {
        (0..self.rooms.len()).filter(|n| self.takes(*n)).count()
    }
}

/// A message `/msg` carries to a room that was just opened, until the room's
/// settings and its draft are read.
struct Carried {
    to: MessagePanel,
    message: DraftText,
}

/// A message `/msg` carries to a chat the user is asked about.
pub(super) struct Chat {
    panel: u64,
    account: usize,
    href: String,
    message: DraftText,
    /// The command, which stays in its composer until the chat is there.
    typed: TypedIn,
}

/// What the window keeps of commands about rooms.
#[derive(Default)]
pub(super) struct RoomCommandsUi {
    question: Option<Question>,
    /// How far the question's list is scrolled.
    scroll: ScrollHandle,
    /// Numbers the questions.
    last: u64,
    carried: Option<Carried>,
    chat: Option<Chat>,
    /// Runs that join, leave or change rooms, for the idle signal.
    runs: usize,
    /// The panels of commands that wait for one answer: a room that is
    /// changed or joined without a question, or a chat that is looked for.
    /// One may be gone by then.
    waiting: Vec<u64>,
}

impl RoomCommandsUi {
    /// Whether panel `panel` shows the question.
    pub(super) fn asks(&self, panel: u64) -> bool {
        self.question.as_ref().is_some_and(|q| q.panel == panel)
    }

    /// The field for a reason in panel `panel`'s question, while it waits for
    /// the user.
    pub(super) fn reason(&self, panel: u64) -> Option<&Entity<InputState>> {
        let question = self.question.as_ref().filter(|q| q.panel == panel)?;
        let waits = matches!(question.stage, Stage::Checking | Stage::Asked);
        question.reason.as_ref().filter(|_| waits)
    }

    /// Requests sent and not answered, for the idle signal.
    pub(super) fn pending(&self) -> usize {
        let busy = self
            .question
            .as_ref()
            .is_some_and(|q| q.stage == Stage::Checking);
        usize::from(busy) + self.runs + usize::from(self.carried.is_some()) + self.waiting.len()
    }

    /// The background task that the question of panel `panel` goes on as.
    pub(super) fn task(&self, panel: u64) -> Option<u64> {
        let question = self.question.as_ref()?;
        question
            .task
            .filter(|_| question.panel == panel && question.stage == Stage::Acting)
    }

    /// Forgets the removed account `account`.
    pub(super) fn forget_account(&mut self, account: usize) {
        if self.question.as_ref().is_some_and(|q| q.account == account) {
            self.stop();
        }
        self.carried.take_if(|c| c.to.account == account);
        self.chat.take_if(|c| c.account == account);
    }

    /// Drops the question of a panel that is gone. What was sent for goes
    /// on.
    pub(super) fn keep(&mut self, live: &[u64]) {
        if self
            .question
            .as_ref()
            .is_some_and(|q| !live.contains(&q.panel))
        {
            self.stop();
        }
        self.chat.take_if(|c| !live.contains(&c.panel));
    }

    /// Closes the question, and asks nothing more for it. What was agreed to
    /// goes on.
    fn stop(&mut self) {
        if let Some(question) = self.question.take() {
            question.stopped.set(true);
        }
    }

    /// The command that waited in `panel` has its answer.
    /// Has panel `panel`'s command wait for its answer.
    pub(super) fn waits(&mut self, panel: u64) {
        self.waiting.push(panel);
    }

    /// The command of panel `panel` has its answer.
    pub(super) fn answered(&mut self, panel: u64) {
        if let Some(at) = self.waiting.iter().position(|p| *p == panel) {
            self.waiting.remove(at);
        }
    }

    /// The open question, if it still is the one numbered `id`.
    fn of(&mut self, id: u64) -> Option<&mut Question> {
        self.question.as_mut().filter(|q| q.id == id)
    }

    /// The panels the state names, for the workspace walk's check.
    #[cfg(test)]
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![
            (
                "room_commands.question",
                self.question.iter().map(|q| q.panel).collect(),
            ),
            (
                "room_commands.chat",
                self.chat.iter().map(|c| c.panel).collect(),
            ),
        ]
    }
}

/// The view model of the question about rooms.
#[derive(Debug)]
pub struct RoomsSnap {
    /// `join`, `leave`, `name` or `topic`.
    pub act: &'static str,
    /// `checking`, `asked`, `acting` or `finished`.
    pub stage: &'static str,
    /// Whether it only shows what would happen.
    pub dry_run: bool,
    /// How each room fares: `listed`, `warned`, `sent`, `done` or `failed`.
    pub rooms: Vec<&'static str>,
    /// The places, from 1, of the rooms the user left out.
    pub left_out: Vec<usize>,
    /// The place, from 1, of the room the keys are on, while rooms can be
    /// left out.
    pub selected: Option<usize>,
    /// How many characters the reason has; none where none can be given.
    pub reason_chars: Option<usize>,
}

/// `n` spaces, in words.
fn counted_spaces(n: usize) -> String {
    format!("{n} {}", if n == 1 { "space" } else { "spaces" })
}

/// The link to a room at `address`, through `via` where its servers are
/// given.
fn room_href(address: &str, via: &[&str]) -> String {
    let mut href = address_link(address);
    for (n, server) in via.iter().enumerate() {
        href.push(if n == 0 { '?' } else { '&' });
        href.push_str("via=");
        href.push_str(server);
    }
    href
}

/// The key of the tick of the room at place `n`.
fn place(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// `n` rooms, in words.
fn counted(n: usize) -> String {
    format!("{n} {}", if n == 1 { "room" } else { "rooms" })
}

/// What became of a room, in the question's words and as a step of its
/// background task; `None` where the account stopped before it answered.
type Outcome = Option<(Fate, Item)>;

/// An answer that is awaited about one room of a question.
enum Awaited {
    /// The account is not connected.
    Nobody,
    /// It has the room already.
    Joined,
    Join(tokio::sync::oneshot::Receiver<Result<(), Failure>>),
    Leave(tokio::sync::oneshot::Receiver<MembershipOutcome>),
    Change(tokio::sync::mpsc::UnboundedReceiver<(usize, EditAnswer)>),
}

impl Awaited {
    /// The answer; with `agreed` a request went out for it.
    async fn outcome(self, agreed: bool) -> Outcome {
        match self {
            Self::Nobody => None,
            Self::Joined => Some((Fate::Done, Item::Done)),
            Self::Join(answer) => Some(match answer.await.ok()? {
                Ok(()) => (Fate::Done, Item::Done),
                Err(failure) => (Fate::Failed(failure.to_string()), failed_item(failure)),
            }),
            Self::Leave(answer) => Some(left(answer.await.ok()?)),
            Self::Change(mut answers) => {
                let (_, answer) = answers.recv().await?;
                Some(changed(&answer, agreed))
            }
        }
    }
}

/// What became of a leave.
fn left(outcome: MembershipOutcome) -> (Fate, Item) {
    match outcome {
        Ok(MembershipChange::Asks {
            notice,
            members_known,
        }) => (Fate::Warned(warnings(notice, members_known)), Item::Failed),
        Ok(_) => (Fate::Done, Item::Done),
        Err(error) => {
            let item = match error {
                MembershipError::Unclear => Item::Unclear,
                MembershipError::Stopped => Item::NotSent,
                _ => Item::Failed,
            };
            (Fate::Failed(error.to_string()), item)
        }
    }
}

/// Why a topic that hides something is not sent.
pub(super) const SPOILER_TOO_LONG: &str =
    "it is too long to be sent with formatting, and its spoilers would show without";

/// What became of a change of a room's settings; with `agreed` it was sent,
/// and otherwise only asked about.
fn changed(answer: &EditAnswer, agreed: bool) -> (Fate, Item) {
    let (why, item) = match answer {
        EditAnswer::Ready => return (Fate::Listed, Item::Failed),
        EditAnswer::Done => return (Fate::Done, Item::Done),
        // Somebody else made the same change meanwhile.
        EditAnswer::Refused(EditRefusal::Unchanged) if agreed => {
            return (Fate::Done, Item::Done);
        }
        EditAnswer::Refused(EditRefusal::Unchanged) => {
            ("it is like that already".to_owned(), Item::Refused)
        }
        EditAnswer::Refused(EditRefusal::NotInRoom) => {
            ("you are not in this room".to_owned(), Item::Refused)
        }
        EditAnswer::Refused(EditRefusal::Level(level)) => {
            (format!("it takes power level {level}"), Item::Refused)
        }
        EditAnswer::SpoilerTooLong => (SPOILER_TOO_LONG.to_owned(), Item::Refused),
        EditAnswer::Failed(failure) => (failure.to_string(), failed_item(*failure)),
        // The other answers are of other changes.
        _ => ("it could not be changed".to_owned(), Item::Failed),
    };
    (Fate::Failed(why), item)
}

/// Asks `account`'s actor to change `room` as `act` says, steered by
/// `stop`, or without one what would become of that. `None` where it has
/// stopped.
fn ask_to_change(
    handle: &dyn AccountHandle,
    room: RoomKey,
    act: &Act,
    stop: Option<Stop>,
) -> Option<tokio::sync::mpsc::UnboundedReceiver<(usize, EditAnswer)>> {
    let edit = act.edit()?;
    let (answers, come) = tokio::sync::mpsc::unbounded_channel();
    let dry = stop.is_none();
    let command = Command::Moderation(ModerationCommand::Edit {
        changes: vec![RoomChange {
            room,
            edit,
            agreed: None,
        }],
        dry,
        stop: stop.unwrap_or_else(|| unlisted().1),
        answers,
    });
    handle.command(command).is_ok().then_some(come)
}

/// Asks `account`'s actor to leave `room`, once the user `agreed`, or
/// what leaving it would lose.
fn ask_to_leave(
    handle: &dyn AccountHandle,
    room: RoomKey,
    agreed: Option<(Stop, Option<Reason>)>,
) -> Option<tokio::sync::oneshot::Receiver<MembershipOutcome>> {
    let (done, answer) = membership_reply();
    let (stop, reason) = agreed.unzip();
    let command = Command::ChangeMembership(ChangeMembership {
        room,
        ask: MembershipAsk::Leave,
        confirmed: stop.is_some(),
        reason: reason.flatten(),
        stop,
        done,
    });
    handle.command(command).is_ok().then_some(answer)
}

/// In the place of a question's number, for the rooms of a space: its
/// browser asks about them. Questions count from 1.
const OF_A_SPACE: u64 = 0;

/// Said of a room whose account stopped before it was asked for.
const STOPPED: &str = "the account is not connected";

impl Workspace {
    /// Carries out a command about rooms from the focused panel, bound to
    /// (`account`, `room`). Whether its draft goes: a dry run's stays, to be
    /// run without the flag.
    pub(super) fn run_room_command(
        &mut self,
        command: RoomCommand,
        (account, room): (usize, RoomKey),
        given: Parsed,
        body: &DraftText,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let panel = self.layout.focused_panel().raw();
        if self.question_waits(panel) {
            self.refuse(LINK_WAITS, cx);
            return false;
        }
        if self.room_commands.waiting.contains(&panel) {
            self.refuse("Refused: the last command has no answer yet", cx);
            return false;
        }
        let Some(typed) = self.typed_in(body, window, cx) else {
            return false;
        };
        match command {
            RoomCommand::Join => self.join_rooms(typed, account, &given, window, cx),
            RoomCommand::Knock => self.knock_command(typed, account, &given, window, cx),
            RoomCommand::Leave => self.leave_rooms(panel, (account, room), &given, window, cx),
            RoomCommand::Message => {
                self.msg_command(typed, account, given, window, cx);
                // The draft goes once the chat is there.
                false
            }
            RoomCommand::ResendState => {
                self.resend_state((account, room), Some(typed), window, cx);
                // The command goes once it is done.
                false
            }
            RoomCommand::Topic | RoomCommand::Name => {
                let topic = command == RoomCommand::Topic;
                self.change_rooms(topic, (account, room), &given, typed, window, cx)
            }
        }
    }

    /// Says that a command was not carried on with, because the user did
    /// something else before its answer came.
    pub(super) fn went_on(&mut self, name: &str, cx: &mut Context<'_, Self>) {
        self.refuse(
            format!(
                "Refused: /{name}: you went on to something else before it was ready; run it again"
            ),
            cx,
        );
    }

    /// `/topic` and `/roomname`: one room is changed at once, and several
    /// are listed first.
    fn change_rooms(
        &mut self,
        topic: bool,
        (account, here): (usize, RoomKey),
        given: &Parsed,
        typed: TypedIn,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let text = given.rest.text.trim().to_owned();
        let command = if topic { "topic" } else { "roomname" };
        let wrong = match (text.is_empty(), given.has(CLEAR)) {
            (true, false) => Some("it has no text; --clear takes the old one away"),
            (false, true) => Some("--clear takes no text"),
            _ if !topic && text.contains('\n') => Some("a name has one line"),
            _ => None,
        };
        if let Some(wrong) = wrong {
            self.refuse(format!("Refused: /{command}: {wrong}"), cx);
            return false;
        }
        let Some((rooms, _)) = self.rooms_given(account, here, given, false) else {
            self.refuse(
                format!(
                    "Refused: /{command}: this account is in no room of one of those addresses"
                ),
                cx,
            );
            return false;
        };
        let act = if topic {
            Act::Topic(text)
        } else {
            Act::Name(text)
        };
        let dry = given.has(DRY_RUN);
        if let [room] = rooms.as_slice()
            && !dry
        {
            self.change_one(account, *room, act, typed, window, cx);
            // The draft goes once it is done.
            return false;
        }
        let panel = self.layout.focused_panel().raw();
        let rooms = rooms
            .into_iter()
            .map(|room| (Which::Room(room), Fate::Listed))
            .collect();
        self.ask_rooms_about(panel, account, act, rooms, (dry, None), window, cx);
        self.run_rooms(given.has(YES) && !dry, window, cx);
        !dry
    }

    /// Changes one room, and takes the command out of its composer once that
    /// is done.
    fn change_one(
        &mut self,
        account: usize,
        room: RoomKey,
        act: Act,
        typed: TypedIn,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (_steers, stop) = unlisted();
        let model = self.accounts.get(account).filter(|m| !m.removed);
        let asked = model.and_then(|m| ask_to_change(&*m.handle, room, &act, Some(stop)));
        let Some(mut answers) = asked else {
            return self.refuse("Refused: the account is not connected", cx);
        };
        let panel = self.layout.focused_panel().raw();
        self.room_commands.waiting.push(panel);
        self.status = Some("Changing the room…".into());
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let answer = answers.recv().await;
            let fate = answer.map_or_else(
                || Fate::Failed(STOPPED.to_owned()),
                |(_, answer)| changed(&answer, true).0,
            );
            let _updated = this.in_place(cx, |this, window, cx| {
                this.room_commands.answered(panel);
                this.status = None;
                let topic = matches!(act, Act::Topic(_));
                if let Fate::Failed(why) = fate {
                    let command = if topic { "topic" } else { "roomname" };
                    this.status = Some(StatusLine::failed(format!("/{command}: {why}")));
                } else {
                    let did = if topic {
                        "Changed the topic"
                    } else {
                        "Changed the room's name"
                    };
                    this.notice = Some(did.into());
                    this.take_command(typed, window, cx);
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    fn join_rooms(
        &mut self,
        typed: TypedIn,
        account: usize,
        given: &Parsed,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let via = given.texts(VIA);
        let mut rooms: Vec<(Which, Fate)> = Vec::new();
        for named in &given.named {
            let which = match named {
                Named::Mention(MentionTo::Room(room)) => Which::Room(*room),
                Named::Id(address) => {
                    let href = room_href(address, &via);
                    if MatrixUri::parse_link(&href).is_none() {
                        self.refuse(
                            "Refused: /join: --via takes a server's name, such as example.org",
                            cx,
                        );
                        return false;
                    }
                    Which::Link {
                        href,
                        address: address.clone(),
                    }
                }
                Named::Mention(_) | Named::Pattern(_) => continue,
            };
            if !rooms.iter().any(|(other, _)| *other == which) {
                rooms.push((which, Fate::Listed));
            }
        }
        let dry = given.has(DRY_RUN);
        let why = given.text(REASON).unwrap_or_default();
        let has = |which: &Which| match which {
            Which::Room(_) => true,
            Which::Link { address, .. } => self.room_at(account, address).is_some(),
        };
        if !why.trim().is_empty() && rooms.iter().any(|(which, _)| has(which)) {
            self.refuse(
                "Refused: /join: you are in one of those rooms or invited to it, so there is no \
                 join to give a reason for",
                cx,
            );
            return false;
        }
        if let [(which, _)] = rooms.as_slice()
            && !dry
        {
            // The command names the one room it joins, so it is the question
            // itself, as the button of the navigator's dialog is (LA-9).
            match which.clone() {
                Which::Room(room) => {
                    self.take_command(typed, window, cx);
                    self.show_room(account, room, window, cx);
                }
                Which::Link { href, .. } => {
                    self.join_one(account, href, Reason::given(why), typed, window, cx);
                }
            }
            // The draft goes once the room is there.
            return false;
        }
        let panel = self.layout.focused_panel().raw();
        let asked = (dry, Some(why));
        self.ask_rooms_about(panel, account, Act::Join, rooms, asked, window, cx);
        if given.has(YES) && !dry {
            self.confirm_rooms(window, cx);
        }
        !dry
    }

    /// `/knock`: asks to join one room. The question comes once the
    /// homeserver has said what the room is.
    fn knock_command(
        &mut self,
        typed: TypedIn,
        account: usize,
        given: &Parsed,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let place = match given.named.first() {
            Some(Named::Mention(MentionTo::Room(room))) => Place::Room(*room),
            Some(Named::Id(address)) => {
                let href = room_href(address, &given.texts(VIA));
                if MatrixUri::parse_link(&href).is_none() {
                    self.refuse(
                        "Refused: /knock: --via takes a server's name, such as example.org",
                        cx,
                    );
                    return false;
                }
                Place::Link(href)
            }
            _ => {
                self.refuse(
                    "Refused: /knock: write the room's address, such as #room:example.org",
                    cx,
                );
                return false;
            }
        };
        let reason = given.text(REASON).unwrap_or(given.rest.text.as_str());
        let wish = Wish {
            panel: self.layout.focused_panel().raw(),
            account,
            place,
            join_refused: false,
            reason: reason.trim().to_owned(),
            from: From::Command {
                typed: Box::new(typed),
                yes: given.has(YES),
            },
        };
        self.ask_to_knock(wish, window, cx);
        // The draft goes once the question is there.
        false
    }

    /// Joins the room a link names, and opens it.
    fn join_one(
        &mut self,
        account: usize,
        href: String,
        reason: Option<Reason>,
        typed: TypedIn,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let why = reason
            .as_ref()
            .map_or_else(String::new, |r| r.text().to_owned());
        let Some(answer) = self.follow_link(account, href.clone(), true, reason) else {
            return self.refuse("Refused: the account is not connected", cx);
        };
        self.status = Some("Joining…".into());
        let panel = self.layout.focused_panel().raw();
        self.room_commands.waiting.push(panel);
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await.ok();
            let _updated = this.in_place(cx, |this, window, cx| {
                this.room_commands.answered(panel);
                this.status = None;
                match outcome {
                    Some(Ok(LinkTarget::Room { room, .. })) => {
                        this.navigator.arriving = Some(Arriving::new(account, room, false));
                        // Focus moves only on what the user does (D11): not
                        // once they have gone on to something else.
                        let goes_on = this.goes_on(&typed, window, cx);
                        this.take_command(typed, window, cx);
                        if goes_on {
                            this.show_room_later(account, room, window, cx);
                        } else {
                            this.notice = Some("Joined the room".into());
                        }
                    }
                    Some(Ok(_)) => {}
                    // It may be a room that takes requests to join.
                    Some(Err(LinkError::JoinForbidden)) => {
                        let wish = Wish {
                            panel,
                            account,
                            place: Place::Link(href),
                            join_refused: true,
                            reason: why,
                            from: From::Command {
                                typed: Box::new(typed),
                                yes: false,
                            },
                        };
                        this.ask_to_knock(wish, window, cx);
                    }
                    Some(Err(error)) => {
                        this.status = Some(StatusLine::failed(format!("/join: {error}")));
                    }
                    None => this.status = Some(StatusLine::failed("The account is not connected")),
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks `account`'s actor to open a link; `None` where it has stopped.
    fn follow_link(
        &self,
        account: usize,
        href: String,
        confirmed: bool,
        reason: Option<Reason>,
    ) -> Option<tokio::sync::oneshot::Receiver<LinkOutcome>> {
        let (done, answer) = link_reply();
        let command = Command::Links(LinkCommand::Open {
            href,
            confirmed,
            reason,
            // No command confirms a chat: `/msg` asks as a link does.
            own: None,
            done,
        });
        let model = self.accounts.get(account).filter(|m| !m.removed)?;
        model.handle.command(command).is_ok().then_some(answer)
    }

    fn leave_rooms(
        &mut self,
        panel: u64,
        (account, here): (usize, RoomKey),
        given: &Parsed,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let mut rooms: Vec<(Which, Fate)> = Vec::new();
        for named in &given.named {
            let room = match named {
                Named::Mention(MentionTo::Room(room)) => Some(*room),
                Named::Id(address) => self.room_at(account, address),
                Named::Mention(_) | Named::Pattern(_) => None,
            };
            let Some(room) = room else {
                self.refuse(
                    "Refused: /leave: this account is in no room of one of those addresses",
                    cx,
                );
                return false;
            };
            if !rooms.iter().any(|(which, _)| *which == Which::Room(room)) {
                rooms.push((Which::Room(room), Fate::Listed));
            }
        }
        if rooms.is_empty() {
            rooms.push((Which::Room(here), Fate::Listed));
        }
        // Leaving the room this was typed in closes the question with its
        // panel, so that room goes last.
        rooms.sort_by_key(|(which, _)| *which == Which::Room(here));
        let space = rooms.iter().any(|(which, _)| match which {
            Which::Room(room) => self.accounts.get(account).is_some_and(|model| {
                Self::timeline_entry(model, *room).is_some_and(|entry| entry.space)
            }),
            Which::Link { .. } => false,
        });
        if space {
            self.refuse(
                "Refused: /leave: one of them is a space, which is left from the navigator",
                cx,
            );
            return false;
        }
        let dry = given.has(DRY_RUN);
        let asked = (dry, Some(given.text(REASON).unwrap_or_default()));
        self.ask_rooms_about(panel, account, Act::Leave, rooms, asked, window, cx);
        self.run_rooms(false, window, cx);
        !dry
    }

    /// The room of `account` that `address` names.
    pub(super) fn room_at(&self, account: usize, address: &str) -> Option<RoomKey> {
        let model = self.accounts.get(account)?;
        let entry = model.rooms.iter().find(|entry| entry.address == address)?;
        Some(entry.room)
    }

    /// Opens the question about `rooms` in panel `panel`, which with `dry`
    /// only shows what would happen, and which starts with the reason `why`
    /// where its requests take one.
    #[expect(
        clippy::too_many_arguments,
        reason = "the question's parts and gpui's two"
    )]
    fn ask_rooms_about(
        &mut self,
        panel: u64,
        account: usize,
        act: Act,
        rooms: Vec<(Which, Fate)>,
        (dry, why): (bool, Option<&str>),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let base = format!("kyubi.panel.{}.{panel}.rooms", self.focused_view());
        // A dry run sends none, so it asks for none.
        let reason = why
            .filter(|_| !dry)
            .map(|why| reason_field(&base, why, window, cx));
        self.room_commands.stop();
        self.room_commands.last += 1;
        let mut ticks = Ticks::new();
        let places: Vec<u64> = (0..rooms.len()).map(place).collect();
        ticks.step(&places, None, TickStep::All);
        self.room_commands.question = Some(Question {
            id: self.room_commands.last,
            panel,
            account,
            act,
            dry,
            rooms,
            ticks,
            at: 0,
            from_ticks: false,
            reason,
            stage: Stage::Asked,
            stopped: Rc::default(),
            task: None,
        });
        self.data_revision += 1;
        // The question takes the keys from the composer, where the command
        // was typed just now.
        self.activate_sidebar(panel, false);
        self.sync_focus(window, cx);
        cx.notify();
    }

    /// `rooms::Confirm`: does what the focused panel's question lists.
    pub(super) fn confirm_rooms(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        let question = self.room_commands.question.as_ref();
        let Some(question) = question.filter(|q| q.panel == panel) else {
            return self.refuse("Refused: no question is waiting", cx);
        };
        let ticks_of = question.from_ticks.then_some(question.account);
        match question.stage {
            Stage::Asked if question.dry => self.cancel_rooms(window, cx),
            Stage::Asked if !question.goes() => {
                self.refuse("Refused: there is nothing to do here", cx);
            }
            Stage::Asked => {
                self.keys_from_reason(window, cx);
                self.leave_out_unticked();
                if let Some(account) = ticks_of {
                    self.ticks_handed_over(account);
                }
                self.run_rooms(true, window, cx);
            }
            Stage::Checking | Stage::Acting => {
                self.refuse("Refused: the homeserver has not answered yet", cx);
            }
            Stage::Finished => self.cancel_rooms(window, cx),
        }
    }

    /// Takes the rooms the user left out off the question, which is agreed
    /// to.
    fn leave_out_unticked(&mut self) {
        let Some(question) = self.room_commands.question.as_mut() else {
            return;
        };
        let taken: Vec<bool> = (0..question.rooms.len())
            .map(|n| question.takes(n))
            .collect();
        let mut taken = taken.into_iter();
        question.rooms.retain(|_| taken.next().unwrap_or(true));
        let places = question.places();
        question.ticks = Ticks::new();
        question.ticks.step(&places, None, TickStep::All);
        question.at = 0;
    }

    /// `rooms::SelectNext` and `SelectPrev`: the keys go to another room of
    /// the focused panel's question.
    fn step_in_rooms(&mut self, step: NavStep, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        let question = self.room_commands.question.as_mut();
        let question = question.filter(|q| q.panel == panel && q.offers_ticks());
        let Some(question) = question else {
            return self.refuse("Refused: no question lists several rooms", cx);
        };
        if let Some(at) = super::move_in(Some(question.at), question.rooms.len(), step) {
            question.at = at;
            self.room_commands.scroll.scroll_to_item(at);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `rooms::Mark` and `MarkRoom`: leaves the room at place `room`, from 1,
    /// out of the focused panel's question or takes it back in; without a
    /// place, the one the keys are on.
    fn tick_asked_room(&mut self, room: Option<usize>, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        let question = self.room_commands.question.as_mut();
        let question = question.filter(|q| q.panel == panel && q.offers_ticks());
        let Some(question) = question else {
            return self.refuse("Refused: no question lists several rooms", cx);
        };
        let at = room.map_or(Some(question.at), |room| room.checked_sub(1));
        let Some(at) = at.filter(|at| *at < question.rooms.len()) else {
            return self.refuse("Refused: the question lists no such room", cx);
        };
        let places = question.places();
        question
            .ticks
            .step(&places, Some(question.at), TickStep::Tick(at));
        question.at = at;
        self.data_revision += 1;
        cx.notify();
    }

    /// `rooms::Cancel`: closes the focused panel's question, or while
    /// requests go out stops those that have not.
    pub(super) fn cancel_rooms(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        if !self.room_commands.asks(panel.raw()) {
            return;
        }
        if let Some(task) = self.room_commands.task(panel.raw()) {
            self.end_task(task, cx);
            return;
        }
        self.room_commands.stop();
        self.data_revision += 1;
        self.keys_to_composer(panel.raw(), window, cx);
        cx.notify();
    }

    /// `room::Leave` in the navigator while rooms or spaces are ticked: the
    /// question of `/leave` about them, in the navigator. The ticks stay until
    /// the user agrees, so that closing the question loses nothing.
    pub(super) fn ask_to_leave_ticked(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.settle_nav_ticks();
        let rooms = self.entries_acted_on();
        if rooms.is_empty() {
            return self.refuse("Refused: the rooms that were selected are gone", cx);
        }
        let panel = self.layout.focused_panel().raw();
        if self.question_waits(panel) {
            return self.refuse(LINK_WAITS, cx);
        }
        let rooms = rooms
            .into_iter()
            .map(|room| (Which::Room(room), Fate::Listed))
            .collect();
        let asked = (false, Some(""));
        self.ask_rooms_about(
            panel,
            self.nav.account,
            Act::Leave,
            rooms,
            asked,
            window,
            cx,
        );
        if let Some(question) = self.room_commands.question.as_mut() {
            question.from_ticks = true;
        }
        self.run_rooms(false, window, cx);
    }

    /// Asks again about the rooms that the background task `task` did not
    /// reach, which leaves the list once the user agrees.
    pub(super) fn ask_about_the_rest(
        &mut self,
        task: u64,
        account: usize,
        (act, reason): (Act, Option<Reason>),
        rooms: Vec<Which>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel().raw();
        if self.question_waits(panel) {
            return self.refuse(LINK_WAITS, cx);
        }
        let joins = act == Act::Join;
        let rooms = rooms.into_iter().map(|which| (which, Fate::Listed));
        // The question starts with the reason that was given before.
        let why = match act {
            Act::Join | Act::Leave => Some(reason.as_ref().map_or("", Reason::text)),
            Act::Topic(_) | Act::Name(_) => None,
        };
        let asked = (false, why);
        self.ask_rooms_about(panel, account, act, rooms.collect(), asked, window, cx);
        if let Some(question) = self.room_commands.question.as_mut() {
            question.task = Some(task);
        }
        if !joins {
            self.run_rooms(false, window, cx);
        }
    }

    /// Closes the question of panel `panel` while its requests go out, which
    /// they do from the background tasks then.
    pub(super) fn leave_rooms_question(
        &mut self,
        panel: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.room_commands.task(panel).is_some() {
            self.room_commands.stop();
            self.data_revision += 1;
            self.keys_to_composer(panel, window, cx);
        }
    }

    /// Asks the account about each room of the question in turn: with
    /// `agreed` it joins, leaves or changes them, as a background task, and
    /// without it tells what that would do. The next request goes out once
    /// the last was answered.
    fn run_rooms(&mut self, agreed: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(question) = self.room_commands.question.as_mut() else {
            return;
        };
        question.stage = if agreed {
            Stage::Acting
        } else {
            Stage::Checking
        };
        let (id, account, act) = (question.id, question.account, question.act.clone());
        let reason = question
            .reason
            .as_ref()
            .filter(|_| agreed)
            .and_then(|field| typed(field, cx));
        let stopped = Rc::clone(&question.stopped);
        // Those that the check said cannot be done are not tried.
        let rooms: Vec<(usize, Which)> = question
            .rooms
            .iter()
            .enumerate()
            .filter(|(_, (_, fate))| !matches!(fate, Fate::Failed(_)))
            .map(|(n, (which, _))| (n, which.clone()))
            .collect();
        let before = question.task.filter(|_| agreed);
        // What an earlier run did not do, and now cannot be, stays listed.
        let others: Vec<(Which, String)> = question
            .rooms
            .iter()
            .filter_map(|(which, fate)| match fate {
                Fate::Failed(why) if before.is_some() => Some((which.clone(), sentence(why))),
                _ => None,
            })
            .collect();
        self.data_revision += 1;
        cx.notify();
        if !agreed {
            Self::check_rooms(id, account, act, rooms, stopped, window, cx);
            return;
        }
        // What is asked about again is this task's from here on.
        if let Some(before) = before {
            self.drop_task(before, cx);
        }
        let task = self.send_rooms(id, (account, act, reason), rooms, others, window, cx);
        if let Some(question) = self.room_commands.question.as_mut() {
            question.task = Some(task);
        }
    }

    /// Leaves `rooms` of account `account`, one after another, as a
    /// background task: what the user agreed to in the question of a space,
    /// which is the last of them.
    pub(super) fn leave_space_and(
        &mut self,
        account: usize,
        rooms: Vec<RoomKey>,
        reason: Option<Reason>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        let rooms = rooms.into_iter().map(Which::Room).enumerate().collect();
        let what = (account, Act::Leave, reason);
        let _task = self.send_rooms(OF_A_SPACE, what, rooms, Vec::new(), window, cx);
    }

    /// Carries out `act` on `rooms`, each with its place in question `id`,
    /// as a background task, and lists the `others` in it, which can't be.
    /// Answers with the task.
    fn send_rooms(
        &mut self,
        id: u64,
        (account, act, reason): (usize, Act, Option<Reason>),
        rooms: Vec<(usize, Which)>,
        others: Vec<(Which, String)>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> u64 {
        let (ready, mut stop) = Ready::new();
        let steps = rooms.iter().map(|(_, which)| which);
        let steps = steps.chain(others.iter().map(|(which, _)| which));
        let steps = steps.cloned().map(About::Room).collect();
        let what = What::Rooms {
            act: act.clone(),
            reason: reason.clone(),
        };
        self.room_commands.runs += 1;
        // The actor that has the account now, and no later one: an account
        // that stops ends the command (D682).
        let model = self.accounts.get(account).filter(|m| !m.removed);
        let handle = model.map(|model| Arc::clone(&model.handle));
        let job = Job {
            account: Some(account),
            what,
            steps,
            ready,
        };
        let asked = rooms.len();
        let task = self.run_job_in(job, window, cx, async move |doing, this, cx| {
            let (mut done, mut failed, mut skipped) = (0, 0, 0);
            let mut gone = false;
            for (step, (n, which)) in rooms.iter().enumerate() {
                let outcome = if gone {
                    None
                } else if stop.may_go().await {
                    let asked = this.update(cx, |_, _| {
                        let steers = Some((stop.step(step), reason.clone()));
                        Self::ask_about_room(handle.as_deref(), &act, which, steers)
                    });
                    let Ok(awaited) = asked else {
                        return;
                    };
                    let work = awaited.outcome(true);
                    let marks = |this: &mut Self, way: Way, cx: &mut Context<'_, Self>| {
                        let fate = match way {
                            Way::Out => Fate::Sent,
                            Way::PutOff => Fate::Listed,
                        };
                        this.mark_room(id, *n, fate, cx);
                    };
                    doing.wait_and(work, marks, cx).await
                } else if this
                    .update(cx, |this, _| doing.was_cut_off(this))
                    .unwrap_or(true)
                {
                    None
                } else {
                    let text = Failure::Stopped.to_string();
                    Some((Fate::Failed(text), Item::NotSent))
                };
                let Some((fate, item)) = outcome else {
                    // The account stopped: nothing more is asked of it.
                    gone = true;
                    failed += 1;
                    let _updated = this.update(cx, |this, cx| {
                        this.mark_room(id, *n, Fate::Failed(STOPPED.to_owned()), cx);
                    });
                    continue;
                };
                match item {
                    Item::Done => done += 1,
                    Item::NotSent => skipped += 1,
                    _ => failed += 1,
                }
                let leaves = match (&act, which, item) {
                    (Act::Leave, Which::Room(room), Item::Done) => Some(*room),
                    _ => None,
                };
                let _updated = this.in_place(cx, |this, window, cx| {
                    let why = match &fate {
                        Fate::Failed(why) => Some(sentence(why)),
                        _ => None,
                    };
                    doing.heard(this, step, (item, why), cx);
                    this.mark_room(id, *n, fate, cx);
                    if let Some(room) = leaves {
                        this.close_room((account, room), window, cx);
                    }
                });
            }
            let _updated = this.in_place(cx, |this, window, cx| {
                this.room_commands.runs = this.room_commands.runs.saturating_sub(1);
                doing.over(this, cx);
                this.rooms_ended(id, &act, [done, failed, skipped], window, cx);
            });
        });
        for (at, (_, why)) in others.into_iter().enumerate() {
            self.task_heard(task, asked + at, Item::Failed, Some(why), cx);
        }
        task
    }

    /// Asks what the act would do to each room of question `id`.
    fn check_rooms(
        id: u64,
        account: usize,
        act: Act,
        rooms: Vec<(usize, Which)>,
        stopped: Rc<Cell<bool>>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            for (n, which) in rooms {
                if stopped.get() {
                    return;
                }
                let asked = this.update(cx, |this, cx| {
                    this.mark_room(id, n, Fate::Sent, cx);
                    let model = this.accounts.get(account).filter(|m| !m.removed);
                    let handle = model.map(|model| &*model.handle);
                    Self::ask_about_room(handle, &act, &which, None)
                });
                let Ok(awaited) = asked else {
                    return;
                };
                let fate = awaited
                    .outcome(false)
                    .await
                    .map_or_else(|| Fate::Failed(STOPPED.to_owned()), |(fate, _)| fate);
                let _updated = this.update(cx, |this, cx| this.mark_room(id, n, fate, cx));
            }
            let _updated = this.update(cx, |this, cx| {
                if let Some(question) = this.room_commands.of(id) {
                    question.stage = Stage::Asked;
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks an account's actor, by its `handle`, to carry out `act` on one
    /// room, once the user `agreed`: with what steers it and the reason they
    /// gave. Without, asks what that would do.
    fn ask_about_room(
        handle: Option<&dyn AccountHandle>,
        act: &Act,
        which: &Which,
        agreed: Option<(Stop, Option<Reason>)>,
    ) -> Awaited {
        let Some(handle) = handle else {
            return Awaited::Nobody;
        };
        let awaited = match (act, which) {
            (Act::Leave, Which::Room(room)) => {
                ask_to_leave(handle, *room, agreed).map(Awaited::Leave)
            }
            (Act::Topic(_) | Act::Name(_), Which::Room(room)) => {
                ask_to_change(handle, *room, act, agreed.map(|(stop, _)| stop)).map(Awaited::Change)
            }
            // A room it has is joined already.
            (Act::Join, Which::Room(_)) => Some(Awaited::Joined),
            (_, Which::Link { href, .. }) => agreed.and_then(|(stop, reason)| {
                let (done, answer) = tokio::sync::oneshot::channel();
                let command = Command::Links(LinkCommand::Join {
                    href: href.clone(),
                    reason,
                    stop,
                    done,
                });
                let sent = handle.command(command).is_ok();
                sent.then_some(Awaited::Join(answer))
            }),
        };
        awaited.unwrap_or(Awaited::Nobody)
    }

    /// Notes how the room at place `n` of question `id` fares.
    fn mark_room(&mut self, id: u64, n: usize, fate: Fate, cx: &mut Context<'_, Self>) {
        if let Some(room) = self.room_commands.of(id).and_then(|q| q.rooms.get_mut(n)) {
            room.1 = fate;
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// Every room of question `id` has its answer, or the rest was stopped.
    fn rooms_ended(
        &mut self,
        id: u64,
        act: &Act,
        [done, failed, skipped]: [usize; 3],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.data_revision += 1;
        cx.notify();
        let open = self.room_commands.of(id);
        let verb = match act {
            Act::Join => "Joined",
            Act::Leave => "Left",
            Act::Topic(_) => "Changed the topic of",
            Act::Name(_) => "Renamed",
        };
        let mut said = match done {
            0 => format!("{verb} no room"),
            // All of them, or the question would have to say which is missing.
            1 if id == OF_A_SPACE && failed + skipped == 0 => "Left the space".to_owned(),
            _ if id == OF_A_SPACE && failed + skipped == 0 => {
                format!("Left the space and {} of its rooms", done - 1)
            }
            _ => format!("{verb} {}", counted(done)),
        };
        if failed > 0 {
            let _ok = write!(said, ", {failed} failed");
        }
        if skipped > 0 {
            let _ok = write!(said, ", stopped before {}", counted(skipped));
        }
        if failed > 0 || skipped > 0 {
            // Not all that was agreed to was done.
            self.status = Some(StatusLine::failed(said));
            if let Some(question) = open {
                question.stage = Stage::Finished;
            }
            return;
        }
        self.notice = Some(said.into());
        if open.is_some_and(|q| q.panel == self.layout.focused_panel().raw()) {
            let panel = self.layout.focused_panel().raw();
            self.leave_rooms_question(panel, window, cx);
        } else if self.room_commands.of(id).is_some() {
            self.room_commands.stop();
        }
    }

    /// `/msg`: opens the direct chat with a person, with the message in its
    /// composer. Where there is none it asks before one is started, as a
    /// link to the person does (LA-9). The command stays in its composer
    /// until the chat is there.
    fn msg_command(
        &mut self,
        typed: TypedIn,
        account: usize,
        given: Parsed,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let id = match given.named.first() {
            Some(Named::Id(id)) => Some(id.clone()),
            Some(Named::Mention(MentionTo::User(user))) => self.user_id_of(account, *user),
            _ => None,
        };
        let Some(id) = id else {
            self.refuse(
                "Refused: /msg: write that person's whole user ID, such as @carol:example.org",
                cx,
            );
            return;
        };
        let href = address_link(&id);
        let Some(answer) = self.follow_link(account, href.clone(), false, None) else {
            return self.refuse("Refused: the account is not connected", cx);
        };
        let message = given.rest;
        let panel = self.layout.focused_panel().raw();
        self.room_commands.waiting.push(panel);
        self.status = Some("Looking for the chat…".into());
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await.ok();
            let _updated = this.in_place(cx, |this, window, cx| {
                this.room_commands.answered(panel);
                this.status = None;
                match outcome {
                    Some(Ok(_)) if !this.goes_on(&typed, window, cx) => this.went_on("msg", cx),
                    Some(Ok(LinkTarget::Room { room, .. })) => {
                        this.take_command(typed, window, cx);
                        this.show_room_later(account, room, window, cx);
                        this.carry(account, room, message, cx);
                    }
                    Some(Ok(asks @ (LinkTarget::AskChat { .. } | LinkTarget::AskJoin))) => {
                        let own = match asks {
                            LinkTarget::AskChat { own } => own,
                            LinkTarget::AskJoin | LinkTarget::Room { .. } => None,
                        };
                        let href_asked = href.clone();
                        this.ask_link(
                            panel,
                            LinkAsk::Chat {
                                href: href_asked,
                                own,
                            },
                            cx,
                        );
                        this.room_commands.chat = Some(Chat {
                            panel,
                            account,
                            href,
                            message,
                            typed,
                        });
                        this.sync_focus(window, cx);
                    }
                    Some(Err(error)) => {
                        this.status = Some(StatusLine::failed(format!("/msg: {error}")));
                    }
                    None => this.status = Some(StatusLine::failed("The account is not connected")),
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// The user ID of `user`, from what the window has of the people of its
    /// rooms.
    fn user_id_of(&self, account: usize, user: UserKey) -> Option<String> {
        self.completion.user_id(account, user).or_else(|| {
            let model = self.accounts.get(account)?;
            let mut rows = model.timelines.values().flat_map(|rows| rows.iter());
            let row = rows.find(|row| row.sender == Some(user))?;
            // `sender_name` is the user ID of a sender without a display name.
            Some(
                row.sender_id
                    .clone()
                    .unwrap_or_else(|| row.sender_name.clone()),
            )
        })
    }

    /// The link `href` has its answer in panel `panel`: the command that
    /// waited for the chat, which asks nothing any more. It stays in its
    /// composer as it was typed until the chat opens ([`Self::chat_opens`]).
    pub(super) fn take_chat(&mut self, (panel, account, href): (u64, usize, &str)) -> Option<Chat> {
        let its = |c: &mut Chat| (c.panel, c.account, c.href.as_str()) == (panel, account, href);
        self.room_commands.chat.take_if(its)
    }

    /// The chat `/msg` waited for opens now: takes the command out of its
    /// composer and gives the message for the chat's.
    pub(super) fn chat_opens(
        &mut self,
        chat: Chat,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> DraftText {
        self.take_command(chat.typed, window, cx);
        chat.message
    }

    /// The question of panel `panel` was declined: the command that waited
    /// for it gets the keys back.
    pub(super) fn chat_declined(
        &mut self,
        panel: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let chat = self.room_commands.chat.take_if(|c| c.panel == panel);
        if chat.is_some() {
            self.keys_to_composer(panel, window, cx);
        }
    }

    /// Has `message` go into the composer of (`account`, `room`), which the
    /// focused panel was just opened on, and writing go on there.
    pub(super) fn carry(
        &mut self,
        account: usize,
        room: RoomKey,
        message: DraftText,
        cx: &mut Context<'_, Self>,
    ) {
        let to = self
            .message_panel(self.layout.focused_panel())
            .filter(|at| (at.account, at.room) == (account, room));
        match to {
            Some(to) => {
                self.room_commands.carried = Some(Carried { to, message });
                cx.notify();
            }
            None => self.refuse("Refused: /msg: the chat did not open", cx),
        }
    }

    /// Puts a carried message in its composer once that can take it: behind
    /// the draft there. It runs in every frame.
    pub(super) fn place_carried(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(carried) = self.room_commands.carried.take() else {
            return;
        };
        let to = carried.to;
        if !self.still_at(to) {
            self.status = Some(StatusLine::failed(
                "The message was not kept: its chat is no longer open",
            ));
            return;
        }
        let Some(composer) = self.composers.get(&to.panel).cloned() else {
            self.room_commands.carried = Some(carried);
            return;
        };
        if !self.may_place(to.account, to.room) {
            self.room_commands.carried = Some(carried);
            return;
        }
        // A panel opened just now shows the room's draft first.
        self.mirror_drafts(window, cx);
        if self.layout.focused_panel().raw() == to.panel
            && let Some(at) = self.messages_at(self.layout.focused_panel())
        {
            self.focus_composer_at(at, window, cx);
        }
        if carried.message.text.trim().is_empty() {
            return;
        }
        // An edit is of another message: what is carried goes to the draft
        // that waits behind it (B990).
        let held = self.edits.held(to.panel);
        let held = held.map(|(text, reply)| (text.clone(), reply));
        let mut draft = match &held {
            Some((text, _)) => text.clone(),
            None => self.draft_in(&composer, to.account, cx),
        };
        if !draft.text.is_empty() {
            draft.text.push('\n');
        }
        let start = draft.text.len();
        draft.text.push_str(&carried.message.text);
        draft
            .mentions
            .extend(carried.message.mentions.into_iter().map(|mut mention| {
                mention.range.start += start;
                mention.range.end += start;
                mention
            }));
        if let Some((_, reply)) = held {
            self.edits.hold(to.panel, &draft, reply);
            self.status = Some(BEHIND_EDIT.into());
        } else {
            self.put_draft(&composer, to.account, &draft, window, cx);
        }
        self.keep_used(to.panel, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// The question in panel `p` of view `view`.
    pub(super) fn render_rooms_question(&self, p: u64, view: &str) -> Option<AnyElement> {
        let question = self
            .room_commands
            .question
            .as_ref()
            .filter(|q| q.panel == p)?;
        let model = self.accounts.get(question.account)?;
        let t = &self.tokens;
        let base = format!("kyubi.panel.{view}.{p}.rooms");
        // Spaces are counted as what they are: "2 rooms and 1 space".
        let spaces = question.rooms.iter().enumerate().filter(|(n, (which, _))| {
            let Which::Room(room) = which else {
                return false;
            };
            question.takes(*n) && Self::timeline_entry(model, *room).is_some_and(|e| e.space)
        });
        let spaces = spaces.count();
        let count = match (question.count() - spaces, spaces) {
            (rooms, 0) => counted(rooms),
            (0, spaces) => counted_spaces(spaces),
            (rooms, spaces) => format!("{} and {}", counted(rooms), counted_spaces(spaces)),
        };
        let (does, doing, did) = match question.act {
            Act::Join => ("join", "Joining", "Joined"),
            Act::Leave => ("leave", "Leaving", "Left"),
            Act::Topic(_) => (
                "change the topic of",
                "Changing the topic of",
                "Changed the topic of",
            ),
            Act::Name(_) => ("rename", "Renaming", "Renamed"),
        };
        let text = match &question.act {
            Act::Join | Act::Leave => None,
            Act::Topic(text) | Act::Name(text) if text.is_empty() => {
                Some("The old one is taken away.".to_owned())
            }
            Act::Topic(text) | Act::Name(text) => Some(format!("To: {text}")),
        };
        let title = match (question.stage, question.dry) {
            (_, true) => format!("This would {does} {count}"),
            (Stage::Checking | Stage::Asked, false) => {
                format!("{}?", sentence(&format!("{does} {count}")))
            }
            (Stage::Acting, false) => format!("{doing} {count}…"),
            (Stage::Finished, false) => {
                let done = question
                    .rooms
                    .iter()
                    .filter(|(_, fate)| *fate == Fate::Done);
                format!("{did} {} of {count}", done.count())
            }
        };
        let ticks = question.offers_ticks();
        // What a room is called, without the address it was typed as.
        let named = |n: usize, which: &Which| match which {
            Which::Room(room) => Self::timeline_entry(model, *room)
                .map_or_else(String::new, |entry| entry.name.clone()),
            Which::Link { .. } => format!("Room {}", n + 1),
        };
        // The focus stays on the panel, so a reader is told where the keys
        // are in the list.
        let at = question.at;
        let chosen = question.rooms.get(at).filter(|_| ticks);
        let chosen = chosen.and_then(|(which, _)| {
            let count = question.rooms.len();
            let state = if question.takes(at) {
                "selected"
            } else {
                "left out"
            };
            live_region::selection("kyubi.rooms.selection", Some(&named(at, which)), at, count)
                .map(|region| region.stating(state))
        });
        let rows = question.rooms.iter().enumerate().map(|(n, (which, fate))| {
            let label = named(n, which);
            let name = match which {
                Which::Room(_) => crate::emoji::text(label.clone()).into_any_element(),
                Which::Link { address, .. } => div()
                    .font_family(fonts::code())
                    .child(id_text(address.clone(), &[address.as_str()]))
                    .into_any_element(),
            };
            let said = match fate {
                Fate::Listed => String::new(),
                Fate::Warned(lines) => {
                    let lines: Vec<&str> = lines.iter().map(|(_, text)| *text).collect();
                    lines.join(" ")
                }
                Fate::Sent => "Waiting for the homeserver…".to_owned(),
                Fate::Done => "Done".to_owned(),
                Fate::Failed(why) if question.stage == Stage::Finished => {
                    format!("Not done: {why}")
                }
                Fate::Failed(why) => format!("Cannot be done: {why}"),
            };
            let group: SharedString = format!("rooms-{p}-{n}-row").into();
            let on = question.takes(n);
            let tick = ticks.then(|| {
                self.row_tick(RowTick {
                    panel: None,
                    place: TickPlace::MIDDLE,
                    id: format!("{base}.room.{}.tick", n + 1),
                    group: group.clone(),
                    label: label.clone().into(),
                    on,
                    any: true,
                    tick: Box::new(actions::MarkRoom { room: n + 1 }),
                    draw: Box::new(actions::MarkRoom { room: n + 1 }),
                })
            });
            let left_out = if on { "" } else { ", left out" };
            div()
                .id(SharedString::from(format!("rooms-{p}-{n}")))
                .role(Role::ListItem)
                .aria_label(format!("{label}{left_out}. {said}"))
                .group(group)
                .relative()
                .when(!ticks, |d| {
                    d.accessibility_id(format!("{base}.room.{}", n + 1))
                })
                .when(ticks, |d| {
                    let selected = n == question.at;
                    let mark = actions::MarkRoom { room: n + 1 };
                    d.selectable(format!("{base}.room.{}", n + 1), Some(p), Box::new(mark))
                        .cursor_pointer()
                        .pl(scaled(TICK_MARGIN))
                        .rounded(RADIUS_SMALL)
                        .when(selected, |d| d.bg(t.selection))
                })
                .children(tick)
                .flex()
                .flex_col()
                .child(div().text_size(scaled(13.)).truncate().child(name))
                .children((!said.is_empty()).then(|| {
                    div()
                        .text_size(scaled(12.))
                        .text_color(if matches!(fate, Fate::Failed(_)) {
                            t.danger
                        } else {
                            t.text_muted
                        })
                        .child(said)
                }))
        });
        let list = div()
            .id(SharedString::from(format!("rooms-{p}-list")))
            .role(Role::List)
            .aria_label("Rooms")
            .accessibility_id(format!("{base}.list"))
            .max_h(scaled(220.))
            .overflow_y_scroll()
            .track_scroll(&self.room_commands.scroll)
            .flex()
            .flex_col()
            .gap(scaled(6.))
            .children(rows);
        let mut answers = Vec::new();
        if question.stage == Stage::Asked && !question.dry && question.goes() {
            let verb = match question.act {
                Act::Join => "Join",
                Act::Leave => "Leave",
                Act::Topic(_) => "Change topic",
                Act::Name(_) => "Rename",
            };
            answers.push(Answer::strong("confirm", verb.to_owned(), actions::Confirm));
        }
        if let Some(task) = question.task.filter(|_| question.stage == Stage::Acting) {
            answers.extend(self.task_answers(task));
        }
        let cancel = match question.stage {
            Stage::Acting => "Stop",
            Stage::Finished => "Close",
            Stage::Asked if question.dry => "Close",
            Stage::Asked | Stage::Checking => "Cancel",
        };
        answers.push(Answer::plain("cancel", cancel.to_owned(), actions::Cancel));
        Some(
            self.question(
                Role::AlertDialog,
                &base,
                format!("{title} As {}.", model.label),
            )
            .debug_selector(|| format!("rooms-{p}"))
            .flex_none()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(scaled(14.))
                    .child(title),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(scaled(4.))
                    .text_size(scaled(12.))
                    .text_color(t.text_muted)
                    .child("as")
                    .child(id_draw::name_or_id(
                        model.drawn_name(),
                        model.drawn_id().is_some(),
                    )),
            )
            .children(text.map(|text| {
                div()
                    .text_size(scaled(12.5))
                    .line_clamp(3)
                    .child(crate::emoji::text(text))
            }))
            .child(list)
            .children(chosen)
            .children(
                question
                    .task
                    .filter(|_| question.stage == Stage::Acting)
                    .and_then(|task| self.task_note(task))
                    .map(|note| self.question_note(note)),
            )
            .children(
                self.room_commands
                    .reason(p)
                    .map(|field| self.render_reason(field)),
            )
            .child(self.answers(p, &base, answers, &[]))
            .into_any_element(),
        )
    }

    /// The question's view model, for the snapshot of panel `panel`.
    pub(super) fn rooms_snap(&self, panel: u64, cx: &App) -> Option<RoomsSnap> {
        let question = self.room_commands.question.as_ref();
        let question = question.filter(|q| q.panel == panel)?;
        Some(RoomsSnap {
            act: question.act.name(),
            stage: question.stage.name(),
            dry_run: question.dry,
            rooms: question.rooms.iter().map(|(_, fate)| fate.name()).collect(),
            left_out: (0..question.rooms.len())
                .filter(|n| !question.takes(*n))
                .map(|n| n + 1)
                .collect(),
            selected: question.offers_ticks().then_some(question.at + 1),
            reason_chars: question.reason.as_ref().map(|field| chars(field, cx)),
        })
    }
}
