// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The background tasks of the window's profile
//! ([D680 to D682](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Tasks](../../../../docs/ui-and-keyboard.md#tasks)):
//! commands that act on many people or rooms, a message to several rooms,
//! several settings of a room, and what loads slowly. They are drawn in
//! `tasks_view.rs`.
//!
//! What starts such work says so with [`Workspace::begin_task`], hands its
//! [`Stopper`] over, and tells of every step with [`Workspace::task_heard`].
//! [`Workspace::task_gone`] ends it whatever is left of it, for when nobody
//! answers any more. The task is the work's own from then on: the question it
//! came from may close, and the work goes on here.
//!
//! What a step may become, what is offered, which tasks are listed, in what
//! order and for how long, what the status bar counts and when an end is
//! said are the core's (`kyubi_core::tasks`, BT-1 to BT-19). The shell keeps
//! the clock and the words.
//!
//! A command on several people or rooms that a quit cuts off is kept and
//! listed again (`tasks/kept.rs`). An account's old messages are fetched by
//! the account itself, and listed from what it says (`tasks/fetching.rs`).
//!
//! A task names people and rooms on screen alone. A snapshot and a log line
//! have its number, its kind and its counts (D22, D54).

use std::cell::Cell;
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::future::poll_fn;
use std::pin::pin;
use std::rc::Rc;
use std::task::Poll;
use std::time::{Duration, Instant};

use gpui::{
    Context, InteractiveElement, IntoElement, ScrollStrategy, SharedString,
    UniformListScrollHandle, Window,
};
use kyubi_core::inbox::{Row as ListRow, reselect};
use kyubi_core::navigator::Step as Move;
use kyubi_core::tasks::{
    Does, Entry, Item, Kind, Limits, Offers, Over, Phase, Shows, Summary, Tally, Work, on_list,
    order, outlived, shows, spoken, summary, turns_in,
};
use kyubi_matrix::account::moderation::{Failure, Stopper, Way, Ways};
use kyubi_matrix::account::rows::{RoomKey, RowKey, UserKey};
use kyubi_matrix::account::uploads::UploadNow;
use kyubi_matrix::reason::Reason;
use kyubi_settings::groups::TaskList;

use super::acting::{Target, counted};
use super::cleaning::CleanUp;
use super::command_line::sentence;
use super::deleting::{self, Message};
use super::inbox::Place;
use super::labels::moment;
use super::message_tasks::{OnMessages, OneMessage};
use super::network_map::members::Wanted;
use super::room_commands::{self, Which};
use super::status::StatusLine;
use super::{PanelKind, Workspace, move_in};
use crate::live_region::LiveRegion;
use crate::views::ViewKind;
use kyubi_core::moderation::Act;

mod fetching;
pub(super) mod job;
mod kept;
mod uploads;
mod waits;
pub(super) mod watched;
use fetching::{Fetching, reached_words};
use kept::{Keeping, KeptStep};
use uploads::{sent_share, sent_words};

/// The view's actions (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold integers"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Select a row of the background tasks.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = tasks)]
    #[serde(deny_unknown_fields)]
    pub struct Select {
        /// The task's number.
        pub task: u64,
        /// The place of one of its steps, from 0; the task's own row when
        /// absent.
        #[serde(default)]
        pub step: Option<usize>,
    }

    /// Pause a task, or go on with a paused one. What is on its way to the
    /// homeserver is still answered.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = tasks)]
    #[serde(deny_unknown_fields)]
    pub struct TogglePause {
        /// The task's number; that of the question or the row the keys are
        /// on when absent.
        #[serde(default)]
        pub task: Option<u64>,
    }

    /// Cancel a task: nothing more of it is sent. What was done stays done.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = tasks)]
    #[serde(deny_unknown_fields)]
    pub struct Cancel {
        /// The task's number; that of the question or the row the keys are
        /// on when absent.
        #[serde(default)]
        pub task: Option<u64>,
    }

    /// Ask again about what a task that ended did not do.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = tasks)]
    #[serde(deny_unknown_fields)]
    pub struct TryAgain {
        /// The task's number; the selected row's when absent.
        #[serde(default)]
        pub task: Option<u64>,
    }

    /// Take a task that ended off the list.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = tasks)]
    #[serde(deny_unknown_fields)]
    pub struct Clear {
        /// The task's number; the selected row's when absent.
        #[serde(default)]
        pub task: Option<u64>,
    }

    gpui::actions!(
        tasks,
        [
            /// Open the tasks in the bottom dock, or focus them
            /// where they are.
            Open,
            /// Show the tasks, or hide their dock while they are
            /// on screen there.
            Toggle,
            /// Select the next row.
            SelectNext,
            /// Select the previous row.
            SelectPrev,
            /// Select the first row.
            SelectFirst,
            /// Select the last row.
            SelectLast,
            /// List each person, room or setting of the selected task.
            Unfold,
            /// List the selected task alone.
            Fold,
            /// Unfold or fold the selected task, or open the room of the
            /// selected row.
            OpenSelected,
            /// Pause every task that can pause, or go on with all of them
            /// when none is left to pause.
            TogglePauseAll,
            /// Take every task that ended off the list, but for those that
            /// were cut off.
            ClearFinished,
            /// Close the question of a command that goes on, which is then
            /// in the tasks alone.
            ToBackground,
        ]
    );
}

/// Listens to the actions above on the workspace's root.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &mut Context<'_, Workspace>) -> E {
    root.on_action(cx.listener(|this, _: &actions::Open, w, cx| {
        this.open_in_bottom_dock(ViewKind::Tasks, w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Toggle, w, cx| {
        this.toggle_view(ViewKind::Tasks, w, cx);
    }))
    .on_action(cx.listener(|this, a: &actions::Select, _, cx| {
        this.select_task_row(a.task, a.step, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::SelectNext, _, cx| {
        this.move_task_selection(Move::Next, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::SelectPrev, _, cx| {
        this.move_task_selection(Move::Prev, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::SelectFirst, _, cx| {
        this.move_task_selection(Move::First, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::SelectLast, _, cx| {
        this.move_task_selection(Move::Last, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Unfold, _, cx| {
        this.fold_task(false, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Fold, _, cx| {
        this.fold_task(true, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::OpenSelected, w, cx| {
        this.open_task_row(w, cx);
    }))
    .on_action(cx.listener(|this, a: &actions::TogglePause, _, cx| {
        this.toggle_task_pause(a.task, cx);
    }))
    .on_action(cx.listener(|this, a: &actions::Cancel, _, cx| {
        this.cancel_task(a.task, cx);
    }))
    .on_action(cx.listener(|this, a: &actions::TryAgain, w, cx| {
        this.try_task_again(a.task, w, cx);
    }))
    .on_action(cx.listener(|this, a: &actions::Clear, _, cx| {
        this.clear_task(a.task, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::TogglePauseAll, _, cx| {
        this.toggle_all_pauses(cx);
    }))
    .on_action(cx.listener(|this, _: &actions::ClearFinished, _, cx| {
        this.clear_finished(cx);
    }))
    .on_action(cx.listener(|this, _: &actions::ToBackground, w, cx| {
        this.question_to_background(w, cx);
    }))
}

/// Why a command that was cut off cannot be asked about yet.
const NOT_FOUND_YET: &str = "Refused: the account has not listed its rooms yet";

/// Why one of an account that is paused cannot.
pub(super) const RESTS: &str = "Refused: connect the account first, which is paused";

/// Why one cannot be asked about at all.
const NONE_LEFT: &str = "Refused: the account is in none of the rooms that are left";

/// What a file is fetched for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FetchedTo {
    /// To be saved.
    Save,
    /// To be forwarded.
    Forward,
    /// To have a new copy made, instead of being forwarded as it is.
    Copy,
}

/// What a task does, with what asking about the rest of it takes.
pub(super) enum What {
    /// It acts on people.
    People {
        act: Act,
        /// The reason that was given.
        reason: Option<Reason>,
        /// Whether the list came from a pattern.
        pattern: bool,
        /// Whether the user chose to invite without the room's history.
        unshared: bool,
        /// Whether it answers requests to join.
        answers: bool,
    },
    /// It joins, leaves or changes rooms.
    Rooms {
        act: room_commands::Act,
        /// The reason that was given for a join or a leave.
        reason: Option<Reason>,
    },
    /// It acts on messages. `events` says that types of events were named,
    /// which may be of anything.
    Messages { act: MessagesAct, events: bool },
    /// It looks for what people who were removed or banned wrote in these
    /// rooms, to delete it (D1261).
    LookFor(Rc<CleanUp>),
    /// It marks rooms read, of one account or of several (D1082).
    Read,
    /// It looks further back in rooms for unread messages, of one account or
    /// of several (D1244).
    Look,
    /// It saves settings of this room, and of the rooms of its space.
    Settings(RoomKey),
    /// It upgrades this room, or brings the others along into the one that
    /// replaced it (D1266).
    Upgrade { room: RoomKey, bring: bool },
    /// It acts on ticked messages of this room.
    OnMessages {
        room: RoomKey,
        act: OnMessages,
        /// Whether the user confirmed acting on messages the key pool
        /// decrypted.
        pooled: bool,
    },
    /// It changes several rooms together, for the page with this context.
    Several(u64),
    /// It sends a message, or a file, to several rooms.
    Broadcast { file: bool },
    /// It fetches a file, of so many bytes as its message says.
    Save {
        name: String,
        bytes: Option<u64>,
        to: FetchedTo,
    },
    /// It uploads a file.
    Upload(UploadNow),
    /// It loads the images of this room.
    Images(RoomKey),
    /// Somebody else does it, and nobody can stop it.
    Watched(watched::Watched),
    /// The user waits for it on screen, and it is slow (D1367).
    Waits(waits::Waits),
    /// It fetches the member lists of rooms for the network map, of one
    /// account or of several (D1270).
    Members,
    /// It shares the older messages of rooms ahead, with so many people
    /// invited to this space (D1104). The account does it, at times of its
    /// own.
    Ahead { space: RoomKey, people: usize },
    /// It fetches the old messages of its account.
    Fetch(Fetching),
}

/// What is done to messages.
pub(super) enum MessagesAct {
    /// They are deleted, for the reason that was given.
    Delete { reason: Option<Reason> },
}

impl What {
    const fn kind(&self) -> Kind {
        match self {
            Self::People { .. } => Kind::People,
            Self::Rooms { .. }
            | Self::Ahead { .. }
            | Self::Read
            | Self::Look
            | Self::Members
            | Self::Upgrade { .. }
            | Self::LookFor(_) => Kind::Rooms,
            Self::Messages { .. } | Self::OnMessages { .. } => Kind::Messages,
            Self::Settings(_) | Self::Several(_) => Kind::Settings,
            Self::Broadcast { .. } => Kind::Broadcast,
            // For what the core decides an upload is a file as well.
            Self::Save { .. } | Self::Upload(_) => Kind::Save,
            Self::Images(_) | Self::Waits(_) => Kind::Images,
            Self::Watched(watched) => watched.kind(),
            Self::Fetch(_) => Kind::Fetch,
        }
    }

    /// Its name in a snapshot.
    const fn name(&self) -> &'static str {
        match self {
            Self::Upload(_) => "upload",
            Self::Watched(watched) => watched.name(),
            Self::Waits(waits) => waits.name(),
            _ => kind_name(self.kind()),
        }
    }
}

/// A kind's name in a snapshot.
const fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::People => "people",
        Kind::Rooms => "rooms",
        Kind::Messages => "messages",
        Kind::Settings => "settings",
        Kind::Broadcast => "broadcast",
        Kind::Save => "save",
        Kind::Images => "images",
        Kind::Fetch => "fetch",
    }
}

/// How a task stands, by its name in a snapshot.
pub(super) const fn phase_name(phase: Phase) -> &'static str {
    match phase {
        Phase::Running => "running",
        Phase::Holding => "pausing",
        Phase::Held => "paused",
        Phase::Ending => "cancelling",
        Phase::Over(Over::Done) => "done",
        Phase::Over(Over::Missed) => "missed",
        Phase::Over(Over::Stopped) => "cancelled",
        Phase::Over(Over::Cut) => "cut_off",
    }
}

/// Whom or what one step is about.
pub(super) enum About {
    /// Someone in a room.
    Person(Target),
    /// A message to delete.
    Message(Message),
    /// A room.
    Room(Which),
    /// A setting, of this room.
    Setting(RoomKey, SharedString),
    /// A ticked message.
    OneMessage(OneMessage),
    /// A room or a thread that a message goes to, by its account.
    Sent {
        account: usize,
        room: RoomKey,
        name: String,
    },
    /// A room whose old messages are fetched. Nothing is missing since this
    /// moment, in milliseconds since the Unix epoch.
    Fetched { room: RoomKey, since_ms: u64 },
    /// Someone in a room, or a room, of a command that was read back (D682),
    /// while the account has not said that it has the room.
    Kept(KeptStep),
    /// What the task as a whole is about, or a room of an account that was
    /// removed.
    Unnamed,
}

/// Somebody or a room of a task, told from the others: by its key, or by its
/// ID while the account has not said that it has it.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Named<'a> {
    Key(u64),
    Id(&'a str),
}

impl About {
    /// The person of a step.
    fn who(&self) -> Option<Named<'_>> {
        match self {
            Self::Person(target) => Some(Named::Key(target.user.0)),
            Self::Kept(kept) => kept.user.as_ref().map(|user| Named::Id(user.as_str())),
            _ => None,
        }
    }

    /// The room of a step that acts on a person or a room.
    fn place(&self) -> Option<Named<'_>> {
        match self {
            Self::Person(target) => Some(Named::Key(target.room.0)),
            Self::Kept(kept) => Some(Named::Id(kept.room.as_str())),
            _ => None,
        }
    }

    /// The name of the person of a step.
    fn person_name(&self) -> Option<&str> {
        match self {
            Self::Person(target) => target.name.as_deref(),
            Self::Kept(kept) if kept.user.is_some() => kept.name.as_deref(),
            _ => None,
        }
    }
}

/// One step of a task.
struct Step {
    about: About,
    /// Why it was not done, or what was left out.
    why: Option<String>,
}

impl Step {
    const fn of(about: About) -> Self {
        Self { about, why: None }
    }
}

/// How a step is named.
pub(super) struct StepName {
    /// To a screen reader, which is told no ID.
    pub(super) label: String,
    /// The name that is drawn; none where the ID says it alone.
    pub(super) drawn: Option<String>,
    /// The user ID or the address beside it.
    pub(super) id: Option<String>,
}

/// A task.
pub(super) struct Task {
    id: u64,
    /// The account it acts as; none for a message that goes out through
    /// several.
    account: Option<usize>,
    what: What,
    steps: Vec<Step>,
    work: Work,
    /// How the work is paused and cancelled, where it is a stopper that does
    /// that.
    stopper: Option<Stopper>,
    /// Images that load: how many.
    images: usize,
    began: u64,
    over: Option<(u64, Over)>,
    seen: bool,
    /// Whether its steps are listed.
    open: bool,
    /// Whether it was cut off before Kyubi, or its profile, was started.
    read_back: bool,
}

impl Task {
    /// What the list knows of it, where the user chose `limits`.
    fn entry(&self, limits: Limits) -> Entry {
        Entry {
            shows: self.shows(self.over.map(|(_, over)| over), limits),
            began_ms: self.began,
            over: self.over,
            seen: self.seen,
        }
    }

    /// How it is listed once it has ended as `over` says, or while it goes
    /// on.
    fn shows(&self, over: Option<Over>, limits: Limits) -> Shows {
        let does = Does {
            kind: self.what.kind(),
            reads: matches!(self.what, What::Read),
            steps: match self.what {
                // A search is one step on the way to a question, unless a
                // room has to be looked through again: that is news, also of
                // one room.
                What::LookFor(_) if over.is_none() || self.work.left().is_empty() => 1,
                What::LookFor(_) => self.steps.len().max(2),
                _ => self.steps.len(),
            },
            bytes: match self.what {
                What::Save { bytes, .. } => bytes,
                What::Upload(ref now) => Some(now.bytes).filter(|bytes| *bytes > 0),
                _ => None,
            },
        };
        shows(does, over, limits)
    }

    pub(super) const fn account(&self) -> Option<usize> {
        self.account
    }

    pub(super) fn phase(&self) -> Phase {
        self.work.phase()
    }

    pub(super) fn tally(&self) -> Tally {
        self.work.tally()
    }

    /// Whether it has steps to list one by one.
    pub(super) fn folds(&self) -> bool {
        self.steps.len() > 1
    }

    pub(super) const fn is_open(&self) -> bool {
        self.open
    }

    /// How long the homeserver has it wait still.
    fn waits(&self) -> Option<Duration> {
        matches!(self.phase(), Phase::Running)
            .then(|| self.stopper.as_ref()?.waits())
            .flatten()
    }

    /// What holds it up, or how it ended before its time.
    fn held_up(&self) -> Option<String> {
        let held = hold_words(self.phase(), self.waits(), self.read_back);
        held.or_else(|| match &self.what {
            What::Fetch(fetching) if self.phase() == Phase::Running => {
                fetching.waits_for().map(str::to_owned)
            }
            What::Upload(now) if self.phase() == Phase::Running => Some(sent_words(now)),
            What::Watched(watched) if self.phase() == Phase::Running => watched.stands(),
            _ => None,
        })
    }

    /// How much of it is done, from 0 to 1, for its bar; `None` where one
    /// step says nothing of that.
    pub(super) fn share(&self) -> Option<f32> {
        if let What::Upload(now) = &self.what {
            return Some(sent_share(now));
        }
        if let What::Watched(watched) = &self.what {
            return watched.share;
        }
        let tally = self.tally();
        let told = tally.done + tally.refused + tally.failed + tally.unclear + tally.not_sent;
        let all = told + tally.waiting + tally.out;
        #[expect(clippy::cast_precision_loss, reason = "a bar of 72 pixels")]
        let share = told as f32 / all.max(1) as f32;
        self.folds().then_some(share)
    }

    /// How a step stands.
    pub(super) fn step(&self, at: usize) -> Option<Item> {
        self.work.item(at)
    }

    /// How a step stands, in words.
    pub(super) fn step_words(&self, at: usize) -> Option<String> {
        // Of one that was read back the task's own line says what cut it off.
        let over = self.over.map(|(_, over)| over).filter(|_| !self.read_back);
        let step = self.steps.get(at)?;
        let item = self.work.item(at)?;
        let gone = match (&step.about, item) {
            (About::Kept(kept), _) if item != Item::Done => kept.gone_words(),
            (About::Fetched { since_ms, .. }, Item::Waiting) => return reached_words(*since_ms),
            (About::Fetched { .. }, Item::NotSent) => Some("Not finished"),
            _ => None,
        };
        Some(step_words(item, over, step.why.as_deref().or(gone)))
    }
}

/// A row of the view: a task, or one of its steps.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Row {
    pub(super) task: u64,
    pub(super) step: Option<usize>,
}

impl Row {
    /// The row as the core's rule for a list that changes reads it, which
    /// asks only that two rows never have one number.
    fn listed(self) -> ListRow {
        let step = self.step.map_or(0, |at| at as u64 + 1);
        ListRow::Note {
            event: (self.task << 32) | (step & u64::from(u32::MAX)),
        }
    }
}

/// The user's choice of what is listed, as the core takes it (D1362).
pub(super) fn limits_of(list: &TaskList) -> Limits {
    let count = |n: u32| usize::try_from(n).unwrap_or(usize::MAX);
    Limits {
        after_ms: u64::from(list.list_after_seconds.get()) * 1_000,
        at_once_from: count(list.list_bulk_from.get()),
        marked_read_from: count(list.list_marked_read_from.get()),
        files_from: u64::from(list.list_files_from_mb.get()) * 1_000_000,
        keep_ended: count(list.keep_ended.get()),
    }
}

/// The tasks of a workspace, which has one profile (D240).
pub(super) struct TasksUi {
    /// What the profile's settings say of the list.
    limits: Limits,
    /// In the order they began.
    list: Vec<Task>,
    /// Numbers the tasks, and never starts again.
    last: u64,
    /// The clock's zero.
    since: Instant,
    /// The clock, as of the last change or frame.
    now: u64,
    rows: Vec<Row>,
    selected: Option<usize>,
    pub(super) scroll: UniformListScrollHandle,
    /// Whether the frame being drawn shows the view.
    pub(super) on_screen: Cell<bool>,
    /// The next moment a quiet task comes on the list or leaves it, and the
    /// wait for it.
    wake: Option<(u64, gpui::Task<()>)>,
    /// Draws a countdown or a time again while it is on screen.
    tick: Option<gpui::Task<()>>,
    /// What was said last of a task that ended.
    pub(super) said: SharedString,
    again: bool,
    keeping: Keeping,
    /// How many cancels of its fetching each account's actor was sent: what
    /// it says before it has heard of them all is out of date.
    cancels: HashMap<usize, u32>,
}

/// A clock's time in milliseconds.
fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

impl TasksUi {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            limits: limits_of(&TaskList::default()),
            list: Vec::new(),
            last: 0,
            since: now,
            now: 0,
            rows: Vec::new(),
            selected: None,
            scroll: UniformListScrollHandle::new(),
            on_screen: Cell::new(false),
            wake: None,
            tick: None,
            said: SharedString::default(),
            again: false,
            keeping: Keeping::default(),
            cancels: HashMap::new(),
        }
    }

    pub(super) fn task(&self, id: u64) -> Option<&Task> {
        self.list.iter().find(|task| task.id == id)
    }

    fn task_mut(&mut self, id: u64) -> Option<&mut Task> {
        self.list.iter_mut().find(|task| task.id == id)
    }

    fn entries(&self) -> Vec<Entry> {
        self.list
            .iter()
            .map(|task| task.entry(self.limits))
            .collect()
    }

    /// The rows, in the order they are drawn.
    pub(super) fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub(super) const fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub(super) fn selected_row(&self) -> Option<Row> {
        self.rows.get(self.selected?).copied()
    }

    /// What the status bar's button says.
    pub(super) fn summary(&self) -> Summary {
        summary(&self.entries(), self.limits, self.now)
    }

    /// How many accounts' work is paused: nothing of it is awaited, for the
    /// idle signal. A broadcast's accounts have nothing under way then, and
    /// the fetching of old messages is not counted there.
    pub(super) fn held(&self) -> usize {
        let counts = |task: &&Task| {
            !matches!(task.what.kind(), Kind::Broadcast | Kind::Fetch)
                && task.phase() == Phase::Held
        };
        self.list
            .iter()
            .filter(counts)
            .map(Task::accounts_left)
            .sum()
    }

    /// Whether a task has something left to do at account `account`, be it
    /// paused: an account that rested would cut it off. The fetching of old
    /// messages takes days and goes on by itself at the next connection, so it
    /// keeps no account from resting.
    pub(super) fn go_on_at(&self, account: usize) -> bool {
        let goes_on = |task: &Task, at: usize| {
            matches!(task.work.item(at), Some(Item::Waiting | Item::Out))
                && match task.steps.get(at).map(|step| &step.about) {
                    Some(About::Sent { account: of, .. }) => *of == account,
                    _ => task.account == Some(account),
                }
        };
        self.list
            .iter()
            .filter(|task| task.what.kind() != Kind::Fetch)
            .any(|task| (0..task.steps.len()).any(|at| goes_on(task, at)))
    }

    /// What tasks on the list offer: whether one can pause, whether one can
    /// go on, and whether one can be cleared.
    pub(super) fn offered(&self) -> (bool, bool, bool) {
        let mut offered = (false, false, false);
        for task in &self.list {
            let offers = task.work.offers();
            offered.0 |= offers.hold;
            offered.1 |= offers.go_on;
            offered.2 |= task.clears();
        }
        offered
    }

    /// How many tasks the user has paused, for the view's head.
    pub(super) fn paused(&self) -> usize {
        let paused = |task: &&Task| matches!(task.phase(), Phase::Holding | Phase::Held);
        self.list.iter().filter(paused).count()
    }

    /// How many steps of task `id` have their answer, and how many it has.
    pub(super) fn tally_of(&self, id: u64) -> Option<(usize, usize)> {
        let task = self.task(id)?;
        let left = task.tally().waiting + task.tally().out;
        Some((task.steps.len().saturating_sub(left), task.steps.len()))
    }

    /// Whether rooms are being marked read, be it paused.
    pub(super) fn marks_rooms(&self) -> bool {
        let marks = |task: &Task| matches!(task.what, What::Read) && task.over.is_none();
        self.list.iter().any(marks)
    }

    /// Whether rooms are being looked through, be it paused (D1244).
    pub(super) fn checks_rooms(&self) -> bool {
        let looks = |task: &Task| matches!(task.what, What::Look) && task.over.is_none();
        self.list.iter().any(looks)
    }

    /// The task that fetches member lists, be it paused, and how far it is.
    pub(super) fn fetches_members(&self) -> Option<(u64, Tally)> {
        let fetches = |task: &&Task| matches!(task.what, What::Members) && task.over.is_none();
        let task = self.list.iter().find(fetches)?;
        Some((task.id, task.tally()))
    }

    /// Forgets the tasks of a removed account, and the names of its rooms.
    pub(super) fn forget_account(&mut self, account: usize) {
        let _fetched = self.fetching_gone(account);
        let _uploaded = self.uploads_gone(account);
        let _waited = self.waits_gone(account);
        self.list.retain(|task| {
            let stays = task.account != Some(account);
            // Its actor may go on for a while: the account moves elsewhere.
            if !stays && let Some(stopper) = &task.stopper {
                stopper.stop();
            }
            stays
        });
        // What goes through several accounts, one after another, ends whole.
        let marks = self.list.iter_mut().filter(|task| {
            let of_it =
                |s: &Step| matches!(s.about, About::Sent { account: of, .. } if of == account);
            matches!(task.what, What::Read | What::Look | What::Members)
                && task.steps.iter().any(of_it)
        });
        for task in marks {
            if task.work.end()
                && let Some(stopper) = &task.stopper
            {
                stopper.stop();
            }
        }
        for step in self.list.iter_mut().flat_map(|task| &mut task.steps) {
            if matches!(step.about, About::Sent { account: of, .. } if of == account) {
                step.about = About::Unnamed;
            }
        }
        // It may name somebody of the account, and has been said.
        self.said = SharedString::default();
    }

    /// Moves the steps about messages of (`account`, `room`) to the rows that
    /// now stand for them, where `carried` names one (by the old key, the
    /// new).
    pub(super) fn carry(&mut self, account: usize, room: RoomKey, carried: &HashMap<u64, u64>) {
        let of = self.list.iter_mut().filter(|t| t.account == Some(account));
        let to = |row: RowKey| carried.get(&row.0).copied().map(RowKey);
        for step in of.flat_map(|task| &mut task.steps) {
            match &mut step.about {
                About::OneMessage(one) if one.room == room => {
                    one.row = to(one.row).unwrap_or(one.row);
                }
                About::Message(message) => message.which.carry(room, to),
                _ => {}
            }
        }
    }

    /// Every task by its number, also one that is not slow enough to be
    /// shown.
    #[cfg(test)]
    pub(super) fn all(&self) -> impl DoubleEndedIterator<Item = (u64, &Task)> {
        self.list.iter().map(|task| (task.id, task))
    }

    /// Whether nothing of an account is kept.
    #[cfg(test)]
    pub(super) fn holds_nothing_of(&self, account: usize) -> bool {
        self.said.is_empty()
            && self.list.iter().all(|task| {
                task.account != Some(account)
                    && !task.steps.iter().any(
                        |s| matches!(s.about, About::Sent { account: of, .. } if of == account),
                    )
            })
    }

    /// Brings the rows up to the time `now`, and drops what the core keeps
    /// no longer.
    fn refresh(&mut self, now: u64) {
        self.now = now;
        for gone in outlived(&self.entries(), self.limits, now)
            .into_iter()
            .rev()
        {
            self.list.remove(gone);
        }
        let mut rows = Vec::new();
        for task in order(&self.entries(), self.limits, now)
            .into_iter()
            .filter_map(|at| self.list.get(at))
        {
            let row = Row {
                task: task.id,
                step: None,
            };
            rows.push(row);
            if task.open {
                let steps = 0..task.steps.len();
                rows.extend(steps.map(|at| Row {
                    step: Some(at),
                    ..row
                }));
            }
        }
        if rows == self.rows {
            return;
        }
        let listed = |rows: &[Row]| -> Vec<ListRow> { rows.iter().map(|r| r.listed()).collect() };
        // Of a task that was folded, the task's own row.
        let folded = self.selected_row().and_then(|row| {
            let own = Row { step: None, ..row };
            (!rows.contains(&row)).then(|| rows.iter().position(|r| *r == own))?
        });
        let at = self.selected.unwrap_or(self.rows.len());
        self.selected = folded.or_else(|| reselect(&listed(&self.rows), at, &listed(&rows)));
        self.rows = rows;
    }
}

impl Task {
    /// How many accounts have something of it left to do.
    fn accounts_left(&self) -> usize {
        let steps = self.steps.iter().enumerate();
        let of: BTreeSet<Option<usize>> = steps
            .filter(|(at, _)| matches!(self.work.item(*at), Some(Item::Waiting | Item::Out)))
            .map(|(_, step)| match step.about {
                About::Sent { account, .. } => Some(account),
                _ => self.account,
            })
            .collect();
        of.len()
    }

    /// Whether "Clear finished" takes it: it ended, and was not cut off.
    fn clears(&self) -> bool {
        matches!(self.over, Some((_, over)) if over != Over::Cut)
    }
}

/// Waits for `work`, and hands what its worker reports of the steps
/// meanwhile to `tell`: always before the answer that comes after it.
pub(super) async fn with_ways<T>(
    ways: &mut Ways,
    work: impl Future<Output = T>,
    mut tell: impl FnMut(Vec<(usize, Way)>),
) -> T {
    let mut work = pin!(work);
    loop {
        let (new, done) = poll_fn(|cx| {
            let mut new = Vec::new();
            while let Poll::Ready(Some(way)) = ways.poll_recv(cx) {
                new.push(way);
            }
            if !new.is_empty() {
                return Poll::Ready((new, None));
            }
            let done = std::task::ready!(work.as_mut().poll(cx));
            while let Ok(way) = ways.try_recv() {
                new.push(way);
            }
            Poll::Ready((new, Some(done)))
        })
        .await;
        if !new.is_empty() {
            tell(new);
        }
        if let Some(done) = done {
            return done;
        }
    }
}

/// How a step stands whose request failed so.
pub(super) const fn failed_item(failure: Failure) -> Item {
    match failure {
        Failure::Unclear => Item::Unclear,
        Failure::Stopped => Item::NotSent,
        // The invitation is out.
        Failure::ReasonNotSent => Item::Done,
        // The user's own rule, before anything was sent.
        Failure::HeldBack(_) => Item::Refused,
        Failure::UnknownRoom
        | Failure::UnknownPerson
        | Failure::NoSuchMessage
        | Failure::Unreadable
        | Failure::NotAllowed
        | Failure::TooManyTries
        | Failure::NotEncrypted
        | Failure::Refused
        | Failure::HistoryUnshared
        // A question that opens again has the reason to take away.
        | Failure::ReasonForInvitation
        | Failure::ReasonForJoined => Item::Failed,
    }
}

/// A length of time in words: `14 s`, `2:05` or `1:00:00`.
pub(super) fn time_words(time: Duration) -> String {
    let secs = time.as_millis().div_ceil(1000);
    let (hours, minutes, rest) = (secs / 3600, secs / 60 % 60, secs % 60);
    match (hours, minutes) {
        (0, 0) => format!("{rest} s"),
        (0, _) => format!("{minutes}:{rest:02}"),
        _ => format!("{hours}:{minutes:02}:{rest:02}"),
    }
}

/// How far a task is, in numbers: of how many steps how many are done, and
/// what became of those that are not.
fn counts_words(kind: Kind, tally: Tally, over: bool) -> String {
    let all = tally.waiting
        + tally.out
        + tally.done
        + tally.refused
        + tally.failed
        + tally.unclear
        + tally.not_sent;
    let mut words = if tally.done == all {
        format!("all {all} done")
    } else {
        format!("{} of {all} done", tally.done)
    };
    let left = match kind {
        // A room may have been fetched in part.
        Kind::Fetch => "not finished",
        _ => "not sent",
    };
    for (n, what) in [
        (tally.refused, "not possible"),
        (tally.failed, "failed"),
        (tally.unclear, "not known"),
        (tally.not_sent, left),
    ] {
        if n > 0 {
            let _ok = write!(words, ", {n} {what}");
        }
    }
    if !over && tally.done + tally.waiting + tally.out < all {
        let _ok = write!(words, ", {} left", tally.waiting + tally.out);
    }
    words
}

/// What holds a task up, or how it ended before its time.
fn hold_words(phase: Phase, waits: Option<Duration>, read_back: bool) -> Option<String> {
    let state = match phase {
        Phase::Running => {
            let left = time_words(waits?);
            return Some(format!("The homeserver asked for a pause: {left}"));
        }
        Phase::Holding => "Pauses after the request under way",
        Phase::Held => "Paused",
        Phase::Ending => "Cancelling: the request under way may still be done",
        Phase::Over(Over::Stopped) => "Cancelled",
        Phase::Over(Over::Cut) if read_back => "Cut off before Kyubi started",
        Phase::Over(Over::Cut) => "Cut off: the account stopped",
        Phase::Over(Over::Done | Over::Missed) => return None,
    };
    Some(state.to_owned())
}

/// What a task's line says beside its name: `state`, which holds it up, then
/// its counts.
fn state_words(
    kind: Kind,
    phase: Phase,
    tally: Tally,
    steps: usize,
    state: Option<String>,
    lasted: Duration,
) -> String {
    if steps <= 1 {
        return state.unwrap_or_else(|| match phase {
            Phase::Over(Over::Done) => "Done".to_owned(),
            Phase::Over(_) => "Not done".to_owned(),
            _ if matches!(kind, Kind::Save | Kind::Images) => {
                format!("Loading for {}", time_words(lasted))
            }
            _ => "Under way".to_owned(),
        });
    }
    let counts = sentence(&counts_words(kind, tally, matches!(phase, Phase::Over(_))));
    match state {
        Some(state) => format!("{state}. {counts}"),
        None => counts,
    }
}

/// Whether `rooms` are not all one.
fn several(mut rooms: impl Iterator<Item = RoomKey>) -> bool {
    let first = rooms.next();
    rooms.any(|room| Some(room) != first)
}

/// How a step stands, in words; with why where that is known, or what a step
/// that was done left out.
fn step_words(item: Item, over: Option<Over>, why: Option<&str>) -> String {
    let state = match item {
        Item::Waiting => "Waiting",
        Item::Out => "Under way",
        Item::Done => "Done",
        Item::Refused => "Not possible",
        Item::Failed => "Failed",
        Item::Unclear => "No answer; it may be done",
        Item::NotSent if over == Some(Over::Cut) => "Not sent: the account stopped",
        Item::NotSent => "Not sent",
    };
    match why {
        Some(why) if !matches!(item, Item::Waiting | Item::Out) => why.to_owned(),
        _ => state.to_owned(),
    }
}

/// The view model of the background tasks: nobody and no room by name.
#[derive(Debug)]
pub struct TasksSnap {
    /// The tasks that are listed, in order.
    pub tasks: Vec<TaskSnap>,
    /// The selected row, by its position.
    pub selected: Option<usize>,
    /// What the button in the status bar counts: tasks that go on.
    pub active: usize,
    /// Tasks that ended with a part not done and were not looked at since.
    pub missed: usize,
}

/// One task.
#[derive(Debug)]
pub struct TaskSnap {
    /// Its number.
    pub id: u64,
    /// Its account's position, from 1; none for a message that goes through
    /// several.
    pub account: Option<usize>,
    /// `people`, `rooms`, `messages`, `settings`, `broadcast`, `save`,
    /// `upload`, `images`, `removal`, `tor`, `recovery` or `fetch`.
    pub kind: &'static str,
    /// `running`, `pausing`, `paused`, `cancelling`, `done`, `missed`,
    /// `cancelled` or `cut_off`.
    pub state: &'static str,
    /// Whether it waits because the homeserver asked for a pause.
    pub put_off: bool,
    /// How many steps it has, and how many are done, not done, not known,
    /// and never sent.
    pub steps: usize,
    pub done: usize,
    pub not_done: usize,
    pub unclear: usize,
    pub not_sent: usize,
    /// Whether its steps are listed.
    pub open: bool,
    /// What it offers: `pause`, `go_on`, `cancel` and `try_again`.
    pub offers: Vec<&'static str>,
}

impl Workspace {
    fn tasks_now(&self, cx: &gpui::App) -> u64 {
        let now = cx.background_executor().now();
        millis(now.saturating_duration_since(self.tasks.since))
    }

    /// Lists work of one step for each of `steps`, which is about to begin,
    /// and takes `stopper` to steer it. The number it answers names the task
    /// from here on.
    pub(super) fn begin_task(
        &mut self,
        account: Option<usize>,
        what: What,
        steps: Vec<About>,
        stopper: Option<Stopper>,
        cx: &mut Context<'_, Self>,
    ) -> u64 {
        self.tasks.last += 1;
        let id = self.tasks.last;
        let began = self.tasks_now(cx);
        self.tasks.list.push(Task {
            id,
            account,
            work: Work::begin(what.kind(), steps.len()),
            what,
            steps: steps.into_iter().map(Step::of).collect(),
            stopper,
            images: 0,
            began,
            over: None,
            seen: false,
            open: false,
            read_back: false,
        });
        self.tasks_moved(cx);
        id
    }

    /// What the worker of task `id` reports of steps on their way.
    pub(super) fn task_ways(&mut self, id: u64, ways: &[(usize, Way)], cx: &mut Context<'_, Self>) {
        if let Some(task) = self.tasks.task_mut(id) {
            for (at, way) in ways {
                let item = match way {
                    Way::Out => Item::Out,
                    Way::PutOff => Item::Waiting,
                };
                let _taken = task.work.hear(*at, item);
            }
            self.task_moved(id, cx);
        }
    }

    /// How the step at `at` of task `id` stands, and why where it was not
    /// done.
    pub(super) fn task_heard(
        &mut self,
        id: u64,
        at: usize,
        item: Item,
        why: Option<String>,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(task) = self.tasks.task_mut(id)
            && task.work.hear(at, item)
        {
            if let Some(step) = task.steps.get_mut(at) {
                step.why = why;
            }
            self.task_moved(id, cx);
        }
    }

    /// Nobody works on task `id` any more: what has no answer by now is cut
    /// off. A task that is over stays as it is.
    pub(super) fn task_gone(&mut self, id: u64, cx: &mut Context<'_, Self>) {
        if let Some(task) = self.tasks.task_mut(id) {
            task.work.cut();
            self.task_moved(id, cx);
        }
    }

    /// Kyubi quits, or the profile is disconnected: nothing more of any task
    /// is sent from here on, whenever the accounts stop. A step whose request
    /// went out, reported or not, is one that may be done (D682).
    pub(crate) fn cut_tasks(&mut self, cx: &mut Context<'_, Self>) {
        let mut cut = Vec::new();
        for task in &mut self.tasks.list {
            let Some(stopper) = task.stopper.take() else {
                continue;
            };
            for at in stopper.end() {
                let _news = task.work.hear(at, Item::Out);
            }
            cut.push(task.id);
        }
        for task in cut {
            self.task_gone(task, cx);
        }
        self.network_map_stop_all();
    }

    /// The actor of account `account` has ended, or another takes its place.
    /// A command that has a request there hears of it by the answer that does
    /// not come. A paused one has none, and must not go on at the next actor
    /// (D682). Images that loaded there do not come any more.
    pub(super) fn actor_gone(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        // It goes on by itself when the account is back, and nothing is said
        // of it, paused or not (D683).
        let uploads = self.tasks.uploads_gone(account);
        let waits = self.tasks.waits_gone(account);
        let fetched = self.tasks.fetching_gone(account) || uploads || waits;
        let paused = |task: &&Task| task.account == Some(account) && task.phase() == Phase::Held;
        let paused: Vec<u64> = self
            .tasks
            .list
            .iter()
            .filter(paused)
            .map(|t| t.id)
            .collect();
        for task in paused {
            self.task_gone(task, cx);
        }
        // What it looked for does not come any more.
        self.inbox.looks_gone(account);
        self.previews_let_go(account, cx);
        self.forget_network_map_account(account, false, cx);
        if fetched {
            self.tasks_moved(cx);
        } else {
            self.refresh_tasks(cx);
        }
    }

    /// Whether task `id` was cut off.
    pub(super) fn was_cut_off(&self, id: u64) -> bool {
        let task = self.tasks.task(id);
        task.is_some_and(|task| task.phase() == Phase::Over(Over::Cut))
    }

    /// Those that task `id`, which acts on people, did not do.
    pub(super) fn people_left(&self, id: u64) -> Vec<(RoomKey, UserKey)> {
        let Some(task) = self.tasks.task(id) else {
            return Vec::new();
        };
        let left = task.work.left();
        left.iter()
            .filter_map(|at| match &task.steps.get(*at)?.about {
                About::Person(target) => Some((target.room, target.user)),
                _ => None,
            })
            .collect()
    }

    /// Nothing more of task `id` is sent, by its own worker's word: what
    /// still waits stays undone.
    pub(super) fn task_let_rest_go(&mut self, id: u64, cx: &mut Context<'_, Self>) {
        let steps = self.tasks.task(id).map_or(0, |task| task.steps.len());
        for at in 0..steps {
            let waits = self.tasks.task(id).and_then(|task| task.step(at));
            if waits == Some(Item::Waiting) {
                self.task_heard(id, at, Item::NotSent, None, cx);
            }
        }
        self.task_gone(id, cx);
    }

    /// Takes the saves of the settings of `room` that ended off the list: it
    /// is saved again.
    pub(super) fn drop_ended_settings(
        &mut self,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        self.tasks.list.retain(|task| {
            task.over.is_none()
                || task.account != Some(account)
                || !matches!(task.what, What::Settings(of) if of == room)
        });
        self.tasks_moved(cx);
    }

    /// Takes the ended tasks of the page with `context` off the list: another
    /// takes their place.
    pub(super) fn drop_ended_several(&mut self, context: u64, cx: &mut Context<'_, Self>) {
        self.tasks.list.retain(|task| {
            task.over.is_none() || !matches!(task.what, What::Several(of) if of == context)
        });
        self.tasks_moved(cx);
    }

    /// Takes task `id` off the list: it is asked about again, or nobody
    /// needs to hear of it.
    pub(super) fn drop_task(&mut self, id: u64, cx: &mut Context<'_, Self>) {
        self.tasks.list.retain(|task| task.id != id);
        self.tasks_moved(cx);
    }

    /// Takes task `id` off the list while its rest is asked for again.
    pub(super) fn set_task_aside(&mut self, id: u64, cx: &mut Context<'_, Self>) -> Option<Task> {
        let at = self.tasks.list.iter().position(|task| task.id == id)?;
        let task = self.tasks.list.remove(at);
        self.tasks_moved(cx);
        Some(task)
    }

    /// Lists `task` again, whose rest was not begun.
    pub(super) fn put_task_back(&mut self, task: Task, cx: &mut Context<'_, Self>) {
        self.tasks.list.push(task);
        self.tasks.list.sort_by_key(|task| task.id);
        self.tasks_moved(cx);
    }

    /// Notes the end of task `id` where it came just now, and has it said.
    fn task_moved(&mut self, id: u64, cx: &mut Context<'_, Self>) {
        let now = self.tasks_now(cx);
        let limits = self.tasks.limits;
        let ended = self.tasks.task_mut(id).and_then(|task| {
            let Phase::Over(over) = task.phase() else {
                return None;
            };
            let before = task.entry(limits);
            let after = task.shows(Some(over), limits);
            if before.over.is_none() {
                task.over = Some((now, over));
                task.stopper = None;
            }
            spoken(before, after, limits, now, over).then_some(())
        });
        if ended.is_some()
            && let Some(task) = self.tasks.task(id)
        {
            let said = format!("{}: {}", self.task_title(task), self.task_words(task));
            self.tasks.said = said.into();
            self.tasks.again = !self.tasks.again;
        }
        self.tasks_moved(cx);
    }

    /// Reads what the settings say of the list, which holds at once.
    pub(super) fn task_limits_changed(&mut self, cx: &mut Context<'_, Self>) {
        let limits = limits_of(&self.profile_group::<TaskList>(cx));
        if self.tasks.limits != limits {
            self.tasks.limits = limits;
            self.tasks_moved(cx);
        }
    }

    /// Something about the tasks changed.
    fn tasks_moved(&mut self, cx: &mut Context<'_, Self>) {
        self.refresh_tasks(cx);
        self.keep_tasks(cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Brings the list up to now, and wakes when the core says that it
    /// changes by itself (BT-11).
    pub(super) fn refresh_tasks(&mut self, cx: &mut Context<'_, Self>) {
        let now = self.tasks_now(cx);
        self.tasks.refresh(now);
        // A frame leaves the wait for the same moment as it is.
        let turns = turns_in(&self.tasks.entries(), self.tasks.limits, now)
            .map(|ms| (now.saturating_add(ms), ms));
        if self.tasks.wake.as_ref().map(|(at, _)| *at) == turns.map(|(at, _)| at) {
            return;
        }
        self.tasks.wake = turns.map(|(at, ms)| {
            let wait = cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(ms))
                    .await;
                let _gone = this.update(cx, |this, cx| {
                    this.tasks.wake = None;
                    this.tasks_moved(cx);
                });
            });
            (at, wait)
        });
    }

    /// After a frame: what ended counts as seen where the view was in it,
    /// and a time that runs is drawn again in a second.
    pub(super) fn tasks_drawn(&mut self, cx: &mut Context<'_, Self>) {
        let on_screen = self.tasks.on_screen.replace(false);
        if on_screen {
            for task in &mut self.tasks.list {
                task.seen |= task.over.is_some();
            }
        }
        let now = self.tasks.now;
        let runs = self.tasks.list.iter().any(|task| {
            let loads = matches!(task.what.kind(), Kind::Save | Kind::Images);
            task.waits().is_some()
                || (on_screen
                    && loads
                    && task.over.is_none()
                    && on_list(task.entry(self.tasks.limits), self.tasks.limits, now))
        });
        self.tasks.tick = runs.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let _gone = this.update(cx, |_, cx| cx.notify());
            })
        });
    }

    /// The task the focused panel's question is about, or the one the
    /// selected row of the focused view belongs to.
    fn task_meant(&self) -> Option<u64> {
        let panel = self.layout.focused_panel();
        self.question_task(panel.raw()).or_else(|| {
            (self.panel_kind(panel) == PanelKind::View(ViewKind::Tasks))
                .then(|| self.tasks.selected_row().map(|row| row.task))
                .flatten()
        })
    }

    /// The task that panel `panel`'s question or save turned into.
    pub(super) fn question_task(&self, panel: u64) -> Option<u64> {
        self.room_commands
            .task(panel)
            .or_else(|| self.acting.question(panel)?.running())
            .or_else(|| self.deleting.question(panel)?.running())
            .or_else(|| self.manage.task(panel))
            .or_else(|| self.several_task(panel))
    }

    /// What the task an action names offers now.
    fn offers_of(&self, id: u64) -> Option<Offers> {
        let task = self.tasks.task(id)?;
        let mut offers = task.work.offers();
        if let What::Broadcast { .. } = task.what {
            // The window keeps the text of its last message alone.
            offers.again &= self.broadcast_goes_again(id);
        }
        // The account tries again by itself, and not at all once it was
        // stopped.
        offers.again &= !matches!(task.what, What::Ahead { .. });
        Some(offers)
    }

    /// What the task that the keys are on offers, for the palette and the
    /// menus, and whether it can be cleared.
    pub(super) fn task_offers(&self, task: Option<u64>) -> Option<(Offers, bool)> {
        let id = task.or_else(|| self.task_meant())?;
        let ended = self.tasks.task(id)?.over.is_some();
        Some((self.offers_of(id)?, ended))
    }

    fn refuse_task(&mut self, why: &'static str, cx: &mut Context<'_, Self>) {
        self.status = Some(StatusLine::refused(why));
        cx.notify();
    }

    /// The task an action is about, where it still is there.
    fn named_task(&mut self, task: Option<u64>, cx: &mut Context<'_, Self>) -> Option<u64> {
        let id = task.or_else(|| self.task_meant());
        let Some(id) = id.filter(|id| self.tasks.task(*id).is_some()) else {
            self.refuse_task("Refused: no such task", cx);
            return None;
        };
        self.status = None;
        Some(id)
    }

    /// `tasks::TogglePause`.
    fn toggle_task_pause(&mut self, task: Option<u64>, cx: &mut Context<'_, Self>) {
        let Some(id) = self.named_task(task, cx) else {
            return;
        };
        match self.offers_of(id) {
            Some(Offers { hold: true, .. }) => self.hold_task(id, cx),
            Some(Offers { go_on: true, .. }) => self.go_on_with_task(id, cx),
            _ => self.refuse_task("Refused: this task has nothing left to pause", cx),
        }
    }

    pub(super) fn hold_task(&mut self, id: u64, cx: &mut Context<'_, Self>) {
        let Some(task) = self
            .tasks
            .task_mut(id)
            .filter(|task| task.work.offers().hold)
        else {
            return;
        };
        let _taken = task.work.hold();
        if let Some(stopper) = &task.stopper {
            stopper.hold();
        }
        match task.what {
            What::Broadcast { .. } => self.hold_broadcast(id, cx),
            What::Fetch(_) => self.hold_fetching(id, true),
            _ => {}
        }
        self.task_moved(id, cx);
    }

    fn go_on_with_task(&mut self, id: u64, cx: &mut Context<'_, Self>) {
        let Some(task) = self
            .tasks
            .task_mut(id)
            .filter(|task| task.work.offers().go_on)
        else {
            return;
        };
        let _taken = task.work.go_on();
        if let Some(stopper) = &task.stopper {
            stopper.go_on();
        }
        match task.what {
            What::Broadcast { .. } => self.go_on_with_broadcast(id, cx),
            What::Fetch(_) => self.hold_fetching(id, false),
            _ => {}
        }
        self.task_moved(id, cx);
    }

    /// `tasks::Cancel`.
    fn cancel_task(&mut self, task: Option<u64>, cx: &mut Context<'_, Self>) {
        let Some(id) = self.named_task(task, cx) else {
            return;
        };
        if self.offers_of(id).is_some_and(|offers| offers.end) {
            self.end_task(id, cx);
        } else {
            self.refuse_task("Refused: this task cannot be cancelled now", cx);
        }
    }

    /// Has nothing more sent for task `id`.
    pub(super) fn end_task(&mut self, id: u64, cx: &mut Context<'_, Self>) {
        let Some(task) = self.tasks.task_mut(id) else {
            return;
        };
        if !task.work.end() {
            return;
        }
        if let Some(stopper) = &task.stopper {
            stopper.stop();
        }
        match task.what {
            What::Broadcast { .. } => self.end_broadcast(id, cx),
            What::Save { to, .. } => match to {
                FetchedTo::Save => self.give_up_save(id, cx),
                FetchedTo::Forward => self.give_up_forward(id, cx),
                FetchedTo::Copy => self.give_up_copy(id),
            },
            What::Watched(_) => self.end_watched(id),
            What::Upload(_) => self.end_upload(id),
            What::People { .. }
            | What::Rooms { .. }
            | What::Messages { .. }
            | What::LookFor(_)
            | What::OnMessages { .. }
            | What::Read
            | What::Look
            | What::Members
            | What::Settings(_)
            | What::Upgrade { .. }
            | What::Several(_)
            | What::Images(_)
            | What::Waits(_)
            | What::Ahead { .. } => {}
            What::Fetch(_) => self.end_fetching(id, cx),
        }
        self.task_moved(id, cx);
    }

    /// `tasks::TogglePauseAll`.
    fn toggle_all_pauses(&mut self, cx: &mut Context<'_, Self>) {
        let ids = |offered: fn(&Offers) -> bool, tasks: &TasksUi| -> Vec<u64> {
            let all = tasks.list.iter();
            all.filter(|task| offered(&task.work.offers()))
                .map(|task| task.id)
                .collect()
        };
        let running = ids(|offers| offers.hold, &self.tasks);
        self.status = None;
        if !running.is_empty() {
            for id in running {
                self.hold_task(id, cx);
            }
            return;
        }
        let held = ids(|offers| offers.go_on, &self.tasks);
        if held.is_empty() {
            self.refuse_task("Refused: no task can pause", cx);
        }
        for id in held {
            self.go_on_with_task(id, cx);
        }
    }

    /// `tasks::TryAgain`: opens the command's own question again, with what
    /// is left. The task leaves the list once that is agreed to, with the
    /// rooms or people the user took off the question too. Marking rooms
    /// read asks nothing.
    fn try_task_again(
        &mut self,
        task: Option<u64>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(id) = self.named_task(task, cx) else {
            return;
        };
        if !self.offers_of(id).is_some_and(|offers| offers.again) {
            return self.refuse_task("Refused: nothing of this task is left to do", cx);
        }
        let Some(task) = self.tasks.task(id) else {
            return;
        };
        if task.waits_for_rooms() {
            let rests = task.account.is_some_and(|account| self.rests(account));
            let why = if rests { RESTS } else { NOT_FOUND_YET };
            return self.refuse_task(why, cx);
        }
        let left = task.work.left();
        let left = left.iter().filter_map(|at| task.steps.get(*at));
        if left
            .clone()
            .all(|step| matches!(step.about, About::Kept(_)))
        {
            return self.refuse_task(NONE_LEFT, cx);
        }
        match &task.what {
            What::People {
                act,
                reason,
                pattern,
                unshared,
                answers,
            } => {
                let targets = left
                    .filter_map(|step| match &step.about {
                        About::Person(target) => Some(target.clone()),
                        _ => None,
                    })
                    .collect();
                let Some(account) = task.account else {
                    return;
                };
                let wanted = super::acting::Wanted {
                    account,
                    act: *act,
                    targets,
                    reason: reason.as_ref().map_or("", Reason::text).to_owned(),
                    answers: *answers,
                    pattern: *pattern,
                    yes: false,
                    choose: true,
                    dry: false,
                    delete: None,
                    joined: None,
                    typed: None,
                };
                self.act_on_the_rest(id, (wanted, *unshared), window, cx);
            }
            What::Rooms { act, reason } => {
                let rooms = left
                    .filter_map(|step| match &step.about {
                        About::Room(which) => Some(which.clone()),
                        _ => None,
                    })
                    .collect();
                let (Some(account), act) = (task.account, (act.clone(), reason.clone())) else {
                    return;
                };
                self.ask_about_the_rest(id, account, act, rooms, window, cx);
            }
            What::Messages {
                act: MessagesAct::Delete { reason },
                ..
            } => {
                let messages = left
                    .filter_map(|step| match &step.about {
                        About::Message(message) => Some(message.clone()),
                        _ => None,
                    })
                    .collect();
                let Some(account) = task.account else {
                    return;
                };
                let wanted = deleting::Wanted {
                    account,
                    of: deleting::Of::Listed(messages),
                    reason: reason.as_ref().map_or("", Reason::text).to_owned(),
                    yes: false,
                    dry: false,
                    typed: None,
                };
                self.delete_the_rest(id, wanted, window, cx);
            }
            What::LookFor(wanted) => {
                let rooms = left
                    .filter_map(|step| match &step.about {
                        About::Room(Which::Room(room)) => Some(*room),
                        _ => None,
                    })
                    .collect();
                let wanted = Rc::clone(wanted);
                self.look_again(id, &wanted, rooms, window, cx);
            }
            What::Read | What::Look => {
                let looks = matches!(task.what, What::Look);
                let rooms: Vec<Place> = left
                    .filter_map(|step| match (&step.about, task.account) {
                        (About::Room(Which::Room(room)), Some(account)) => Some((account, *room)),
                        (About::Sent { account, room, .. }, _) => Some((*account, *room)),
                        _ => None,
                    })
                    .collect();
                if looks {
                    self.look_through_the_rest(id, &rooms, cx);
                } else {
                    self.read_the_rest(id, &rooms, cx);
                }
            }
            What::Members => {
                let rooms = left.filter_map(|step| match &step.about {
                    About::Sent {
                        account,
                        room,
                        name,
                    } => Some(Wanted {
                        account: *account,
                        room: *room,
                        name: name.clone(),
                    }),
                    _ => None,
                });
                let rooms = rooms.collect();
                self.fetch_members_again(id, rooms, cx);
            }
            What::Settings(room) => {
                // Its fields still hold what was not saved, where the view
                // stayed open.
                let (Some(account), room) = (task.account, *room) else {
                    return;
                };
                let held = self.manage.holds(account, room);
                self.open_manage(account, room, window, cx);
                if !held {
                    self.notice = Some("What was not saved is gone: change it again".into());
                }
            }
            What::Upgrade { room, .. } => {
                // What is left of it is read anew, and asked about.
                let (Some(account), room) = (task.account, *room) else {
                    return;
                };
                self.open_manage(account, room, window, cx);
                self.ask_upgrade(window, cx);
            }
            What::OnMessages { room, act, pooled } => {
                let left = left
                    .filter_map(|step| match &step.about {
                        About::OneMessage(one) => Some(one.clone()),
                        _ => None,
                    })
                    .collect();
                let (Some(account), room) = (task.account, *room) else {
                    return;
                };
                let act = (act.clone(), *pooled);
                self.messages_again(id, (account, room), act, left, window, cx);
            }
            What::Several(context) => {
                let context = *context;
                if !self.show_several(context, window, cx) {
                    self.notice = Some("What was not changed is gone: choose it again".into());
                }
            }
            What::Broadcast { .. } => self.retry_broadcast(window, cx),
            What::Save { .. }
            | What::Upload(_)
            | What::Images(_)
            | What::Watched(_)
            | What::Waits(_)
            | What::Ahead { .. }
            | What::Fetch(_) => {}
        }
    }

    /// `tasks::Clear`.
    fn clear_task(&mut self, task: Option<u64>, cx: &mut Context<'_, Self>) {
        let Some(id) = self.named_task(task, cx) else {
            return;
        };
        if self.tasks.task(id).is_some_and(|task| task.over.is_some()) {
            self.drop_task(id, cx);
        } else {
            self.refuse_task("Refused: this task still goes on; cancel it first", cx);
        }
    }

    /// `tasks::ClearFinished`.
    fn clear_finished(&mut self, cx: &mut Context<'_, Self>) {
        self.status = None;
        if !self.tasks.offered().2 {
            return self.refuse_task("Refused: no task has ended", cx);
        }
        self.tasks.list.retain(|task| !task.clears());
        self.tasks_moved(cx);
    }

    /// Whether panel `panel` has a question that can close while its work
    /// goes on.
    pub(super) fn goes_to_background(&self, panel: u64) -> bool {
        self.question_task(panel).is_some()
            && self.manage.task(panel).is_none()
            && self.several_task(panel).is_none()
    }

    /// `tasks::ToBackground`: closes the focused panel's question while its
    /// work goes on.
    fn question_to_background(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        if !self.goes_to_background(panel) {
            return self.refuse_task("Refused: no command goes on here", cx);
        }
        self.status = None;
        self.leave_acting(panel, window, cx);
        self.leave_deleting(panel, window, cx);
        self.leave_rooms_question(panel, window, cx);
        self.notice = Some("It goes on in Tasks".into());
        cx.notify();
    }

    fn choose_task_row(&mut self, at: usize, cx: &mut Context<'_, Self>) {
        if at < self.tasks.rows.len() {
            self.tasks.selected = Some(at);
            self.tasks
                .scroll
                .scroll_to_item(at, ScrollStrategy::Nearest);
        }
        self.data_revision += 1;
        cx.notify();
    }

    fn move_task_selection(&mut self, step: Move, cx: &mut Context<'_, Self>) {
        self.refresh_tasks(cx);
        if let Some(at) = move_in(self.tasks.selected, self.tasks.rows.len(), step) {
            self.choose_task_row(at, cx);
        }
    }

    /// The row an action or a menu names.
    pub(super) fn task_row_at(&self, task: u64, step: Option<usize>) -> Option<usize> {
        let row = Row { task, step };
        self.tasks.rows.iter().position(|r| *r == row)
    }

    pub(super) fn select_task_row(
        &mut self,
        task: u64,
        step: Option<usize>,
        cx: &mut Context<'_, Self>,
    ) {
        self.refresh_tasks(cx);
        if let Some(at) = self.task_row_at(task, step) {
            self.choose_task_row(at, cx);
        } else {
            // What follows a press acts on nothing, rather than on the row
            // that took this one's place.
            self.tasks.selected = None;
            self.refuse_task("Refused: this task has left the list", cx);
        }
    }

    /// `tasks::Fold` and `tasks::Unfold`. Folding from a step goes to its
    /// task.
    fn fold_task(&mut self, folded: bool, cx: &mut Context<'_, Self>) {
        let Some(row) = self.tasks.selected_row() else {
            return self.refuse_task("Refused: no task is selected", cx);
        };
        if let Some(task) = self.tasks.task_mut(row.task) {
            task.open = !folded && task.folds();
        }
        self.tasks_moved(cx);
    }

    /// `tasks::OpenSelected`.
    fn open_task_row(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(row) = self.tasks.selected_row() else {
            return self.refuse_task("Refused: no task is selected", cx);
        };
        let Some(task) = self.tasks.task(row.task) else {
            return;
        };
        if row.step.is_none() && task.folds() {
            let open = task.open;
            return self.fold_task(open, cx);
        }
        match self.task_room(task, row.step) {
            Some((account, room)) => self.preview_room(account, room, true, window, cx),
            None => self.refuse_task("Refused: no room to open for this", cx),
        }
    }

    /// The room a row is about, where its account has it.
    pub(super) fn task_room(&self, task: &Task, step: Option<usize>) -> Option<(usize, RoomKey)> {
        let (account, room) = match (&task.what, &task.steps.get(step.unwrap_or(0))?.about) {
            (
                What::Upload(UploadNow { room, .. })
                | What::Images(room)
                | What::OnMessages { room, .. },
                _,
            )
            | (
                _,
                About::Room(Which::Room(room))
                | About::Setting(room, _)
                | About::Fetched { room, .. },
            ) => (task.account?, *room),
            (_, About::Person(target)) => (task.account?, target.room),
            (_, About::Message(message)) => (task.account?, message.by.room),
            (_, About::Sent { account, room, .. }) => (*account, *room),
            (_, About::OneMessage(one)) => (task.account?, one.room),
            (_, About::Room(Which::Link { .. }) | About::Kept(_) | About::Unnamed) => return None,
        };
        let model = self.accounts.get(account).filter(|m| !m.removed)?;
        Self::timeline_entry(model, room).map(|_| (account, room))
    }

    fn task_room_name(&self, account: Option<usize>, room: RoomKey) -> String {
        account
            .and_then(|account| {
                let model = self.accounts.get(account)?;
                let entry = Self::timeline_entry(model, room).map(|entry| &entry.name);
                // A space on the rail is in no list of rooms.
                let tab = || model.strip.iter().find(|tab| tab.space == room);
                entry.or_else(|| tab().map(|tab| &tab.name)).cloned()
            })
            .unwrap_or_else(|| "a room".to_owned())
    }

    /// What a task does, as its line and its end name it.
    pub(super) fn task_title(&self, task: &Task) -> String {
        let steps = task.steps.len();
        match &task.what {
            What::People { act, .. } => {
                let abouts = || task.steps.iter().map(|step| &step.about);
                let people: BTreeSet<_> = abouts().filter_map(About::who).collect();
                let rooms: BTreeSet<_> = abouts().filter_map(About::place).collect();
                let who = match abouts().next().and_then(About::person_name) {
                    Some(name) if people.len() == 1 => name.to_owned(),
                    _ => counted(people.len(), "person", "people"),
                };
                let place = match abouts().next() {
                    Some(About::Person(first)) if rooms.len() == 1 => {
                        self.task_room_name(task.account, first.room)
                    }
                    _ => counted(rooms.len(), "room", "rooms"),
                };
                match act {
                    Act::Invite => format!("Invite {who} to {place}"),
                    Act::Remove => format!("Remove {who} from {place}"),
                    Act::Ban => format!("Ban {who} from {place}"),
                    Act::Unban => format!("Lift the ban of {who} in {place}"),
                    Act::SetLevel(_) => format!("Change the role of {who} in {place}"),
                }
            }
            What::Rooms { act, .. } => {
                let rooms = counted(steps, "room", "rooms");
                match act {
                    room_commands::Act::Join => format!("Join {rooms}"),
                    room_commands::Act::Leave => format!("Leave {rooms}"),
                    room_commands::Act::Topic(_) => format!("Change the topic of {rooms}"),
                    room_commands::Act::Name(_) => format!("Rename {rooms}"),
                }
            }
            What::Messages {
                act: MessagesAct::Delete { .. },
                events,
            } => {
                let messages = || {
                    task.steps.iter().filter_map(|step| match &step.about {
                        About::Message(message) => Some(message),
                        _ => None,
                    })
                };
                let edits = messages().filter(|message| message.edit).count();
                let amount = deleting::Amount {
                    messages: steps - edits,
                    edits,
                };
                let rooms: BTreeSet<_> = messages().map(|m| m.by.room.0).collect();
                let place = match messages().next() {
                    Some(first) if rooms.len() == 1 => {
                        self.task_room_name(task.account, first.by.room)
                    }
                    _ => counted(rooms.len(), "room", "rooms"),
                };
                format!("Delete {} in {place}", amount.words(*events))
            }
            What::LookFor(wanted) => format!(
                "Look for messages of {} in {}",
                counted(wanted.people(), "person", "people"),
                match task.steps.first().map(|step| &step.about) {
                    Some(About::Room(Which::Room(room))) if steps == 1 => {
                        self.task_room_name(task.account, *room)
                    }
                    _ => counted(steps, "room", "rooms"),
                }
            ),
            What::Read => format!("Mark {} read", counted(steps, "room", "rooms")),
            What::Look => format!("Look further back in {}", counted(steps, "room", "rooms")),
            What::Settings(room) => format!(
                "Save {} of {}",
                counted(steps, "setting", "settings"),
                self.task_room_name(task.account, *room)
            ),
            What::Upgrade { room, bring } => {
                let room = self.task_room_name(task.account, *room);
                if *bring {
                    format!("Bring the others along from {room}")
                } else {
                    format!("Upgrade {room}")
                }
            }
            What::OnMessages { room, act, .. } => format!(
                "{} in {}",
                act.title(steps),
                self.task_room_name(task.account, *room)
            ),
            What::Several(_) => {
                let rooms: BTreeSet<RoomKey> = task
                    .steps
                    .iter()
                    .filter_map(|step| match &step.about {
                        About::Setting(room, _) => Some(*room),
                        _ => None,
                    })
                    .collect();
                let is_space =
                    |room: &&RoomKey| task.account.is_some_and(|a| self.is_space(a, **room));
                let spaces = rooms.iter().filter(is_space).count();
                format!(
                    "Make {} in {}",
                    counted(steps, "change", "changes"),
                    super::several::places(rooms.len() - spaces, spaces)
                )
            }
            What::Broadcast { file } => format!(
                "Send a {} to {}",
                if *file { "file" } else { "message" },
                counted(steps, "room", "rooms")
            ),
            What::Save { name, to, .. } => {
                let to = match to {
                    FetchedTo::Save => "save it",
                    FetchedTo::Forward => "forward it",
                    FetchedTo::Copy => "forward a new copy",
                };
                format!("Fetch {name} to {to}")
            }
            What::Upload(now) => format!(
                "Upload {} to {}",
                if now.name.is_empty() {
                    "a file"
                } else {
                    &now.name
                },
                self.task_room_name(task.account, now.room)
            ),
            What::Ahead { space, people } => format!(
                "Share the older messages of {} with {} invited to {}",
                counted(steps, "room", "rooms"),
                counted(*people, "person", "people"),
                self.task_room_name(task.account, *space)
            ),
            What::Watched(watched) => watched.title(),
            What::Waits(waits) => self.waits_title(task.account, waits),
            What::Members => match task.steps.as_slice() {
                [
                    Step {
                        about: About::Sent { name, .. },
                        ..
                    },
                ] => format!("Fetch the member list of {name}"),
                _ => format!(
                    "Fetch the member lists of {}",
                    counted(steps, "room", "rooms")
                ),
            },
            What::Images(room) => format!(
                "Load {} in {}",
                counted(task.images, "image", "images"),
                self.task_room_name(task.account, *room)
            ),
            What::Fetch(_) => match task.steps.as_slice() {
                [
                    Step {
                        about: About::Fetched { room, .. },
                        ..
                    },
                ] => format!(
                    "Fetch old messages of {}",
                    self.task_room_name(task.account, *room)
                ),
                _ => format!("Fetch old messages of {}", counted(steps, "room", "rooms")),
            },
        }
    }

    /// What a task's line says beside its name.
    pub(super) fn task_words(&self, task: &Task) -> String {
        let until = task.over.map_or(self.tasks.now, |(at, _)| at);
        // How far back its one room is.
        let reached = || match task.what {
            What::Fetch(_) if task.steps.len() == 1 => task.step_words(0),
            // Why it was not sent.
            What::Upload(_) | What::Watched(_) if task.step(0) == Some(Item::Failed) => {
                task.step_words(0)
            }
            _ => None,
        };
        state_words(
            task.what.kind(),
            task.phase(),
            task.tally(),
            task.steps.len(),
            task.held_up().or_else(reached),
            Duration::from_millis(until.saturating_sub(task.began)),
        )
    }

    /// What the question a task came from says of it beside its counts.
    pub(super) fn task_note(&self, id: u64) -> Option<String> {
        let task = self.tasks.task(id)?;
        Some(format!("{}.", task.held_up()?))
    }

    /// What one step is about.
    pub(super) fn step_name(&self, task: &Task, at: usize) -> StepName {
        let named = |name: String| StepName {
            label: name.clone(),
            drawn: Some(name),
            id: None,
        };
        match task.steps.get(at).map(|step| &step.about) {
            Some(About::Person(target)) => {
                let name = target.name.as_deref();
                let rooms = task.steps.iter().filter_map(|step| match &step.about {
                    About::Person(target) => Some(target.room),
                    _ => None,
                });
                let room = several(rooms).then(|| self.task_room_name(task.account, target.room));
                let with_room = |name: &str| match &room {
                    Some(room) => format!("{name} in {room}"),
                    None => name.to_owned(),
                };
                StepName {
                    label: with_room(name.unwrap_or("Someone without a name")),
                    drawn: name.map(with_room).or_else(|| room.clone()),
                    id: target.id.clone(),
                }
            }
            Some(About::Message(message)) => {
                let name = message.by.name.as_deref();
                let mut when =
                    moment(message.at_ms).map_or_else(String::new, |at| format!(", {at}"));
                if message.edit {
                    when.push_str(", an edit");
                }
                let rooms = task.steps.iter().filter_map(|step| match &step.about {
                    About::Message(message) => Some(message.by.room),
                    _ => None,
                });
                if several(rooms) {
                    let room = self.task_room_name(task.account, message.by.room);
                    let _ok = write!(when, ", in {room}");
                }
                let label = format!("{}{when}", name.unwrap_or("Someone without a name"));
                StepName {
                    drawn: Some(label.clone()),
                    label,
                    id: message.by.id.clone(),
                }
            }
            Some(About::Kept(kept)) => match (&kept.user, &kept.name) {
                (Some(user), name) => StepName {
                    label: name
                        .as_deref()
                        .unwrap_or("Someone without a name")
                        .to_owned(),
                    drawn: name.clone(),
                    id: Some(user.as_str().to_owned()),
                },
                (None, Some(name)) => named(name.clone()),
                (None, None) => named("A room without a name".to_owned()),
            },
            Some(About::Room(Which::Room(room)) | About::Fetched { room, .. }) => {
                named(self.task_room_name(task.account, *room))
            }
            Some(About::Room(Which::Link { address, .. })) => StepName {
                label: format!("Room {}", at + 1),
                drawn: None,
                id: Some(address.clone()),
            },
            Some(About::Setting(room, setting)) => {
                let rooms = task.steps.iter().filter_map(|step| match &step.about {
                    About::Setting(room, _) => Some(*room),
                    _ => None,
                });
                named(if several(rooms) {
                    let room = self.task_room_name(task.account, *room);
                    format!("{room}: {setting}")
                } else {
                    setting.to_string()
                })
            }
            Some(About::OneMessage(one)) => StepName {
                label: one.said(),
                drawn: one.drawn(),
                id: one.id.clone(),
            },
            Some(About::Sent { name, .. }) => named(name.clone()),
            Some(About::Unnamed) | None => named("A room of a removed account".to_owned()),
        }
    }

    /// Every task's title, with the names of its steps.
    #[cfg(test)]
    pub(super) fn tasks_named(&self) -> Vec<(String, Vec<String>)> {
        let named = |task: &Task| {
            let steps = 0..task.steps.len();
            let steps = steps.map(|at| self.step_name(task, at).label).collect();
            (self.task_title(task), steps)
        };
        self.tasks.list.iter().map(named).collect()
    }

    /// Speaks of tasks that end (BT-14), wherever the keys are.
    pub(super) fn render_tasks_said(&self) -> impl IntoElement {
        LiveRegion::new("kyubi.tasks.said", "Tasks", self.tasks.said.clone())
            .again(self.tasks.again)
    }

    /// The images that room `room` of account `account` waits for: `left`
    /// of them, of which `missed` says whether the last one could not be
    /// loaded.
    pub(super) fn images_load(
        &mut self,
        account: usize,
        room: RoomKey,
        left: usize,
        missed: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let of = |task: &&mut Task| {
            task.over.is_none()
                && task.account == Some(account)
                && matches!(task.what, What::Images(at) if at == room)
        };
        let found = self.tasks.list.iter_mut().find(of);
        match (found, left) {
            (None, 0) => {}
            (None, _) => {
                let what = What::Images(room);
                let id = self.begin_task(Some(account), what, vec![About::Unnamed], None, cx);
                if let Some(task) = self.tasks.task_mut(id) {
                    task.images = left;
                }
            }
            (Some(task), 0) => {
                let id = task.id;
                let item = if missed { Item::Failed } else { Item::Done };
                self.task_heard(id, 0, item, None, cx);
            }
            (Some(task), _) => task.images = left,
        }
    }

    /// Account `account` asks for its images anew, once it can: what loads
    /// for it is not under way any more.
    pub(super) fn images_let_go(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        self.tasks.list.retain(|task| {
            !(task.account == Some(account) && matches!(task.what, What::Images(_)))
        });
        self.refresh_tasks(cx);
    }

    /// The view model of the background tasks, for the snapshot.
    pub(super) fn tasks_snap(&self) -> TasksSnap {
        let summary = self.tasks.summary();
        let tasks = self
            .tasks
            .rows
            .iter()
            .filter(|row| row.step.is_none())
            .filter_map(|row| self.tasks.task(row.task))
            .map(|task| {
                let tally = task.tally();
                let offers = self.offers_of(task.id);
                TaskSnap {
                    id: task.id,
                    account: task.account.map(|at| at + 1),
                    kind: task.what.name(),
                    state: phase_name(task.phase()),
                    put_off: task.waits().is_some(),
                    steps: task.steps.len(),
                    done: tally.done,
                    not_done: tally.refused + tally.failed,
                    unclear: tally.unclear,
                    not_sent: tally.not_sent,
                    open: task.open,
                    offers: offers.map_or_else(Vec::new, |offers| {
                        [
                            (offers.hold, "pause"),
                            (offers.go_on, "go_on"),
                            (offers.end, "cancel"),
                            (offers.again, "try_again"),
                        ]
                        .into_iter()
                        .filter_map(|(on, name)| on.then_some(name))
                        .collect()
                    }),
                }
            })
            .collect();
        TasksSnap {
            tasks,
            selected: self.tasks.selected,
            active: summary.active,
            missed: summary.missed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Tally = Tally {
        waiting: 0,
        out: 0,
        done: 0,
        refused: 0,
        failed: 0,
        unclear: 0,
        not_sent: 0,
    };

    fn words(phase: Phase, tally: Tally, waits: Option<u64>) -> String {
        let waits = waits.map(Duration::from_millis);
        state_words(
            Kind::People,
            phase,
            tally,
            12,
            hold_words(phase, waits, false),
            Duration::ZERO,
        )
    }

    /// A line says how far a task is, why it waits, and what a cancel left.
    #[test]
    fn a_line_says_how_a_task_stands() {
        let tally = Tally {
            waiting: 5,
            out: 1,
            done: 5,
            failed: 1,
            ..NONE
        };
        assert_eq!(
            words(Phase::Running, tally, None),
            "5 of 12 done, 1 failed, 6 left"
        );
        assert_eq!(
            words(Phase::Running, tally, Some(13_200)),
            "The homeserver asked for a pause: 14 s. 5 of 12 done, 1 failed, 6 left"
        );
        let stopped = Tally {
            done: 5,
            unclear: 1,
            not_sent: 6,
            ..NONE
        };
        assert_eq!(
            words(Phase::Over(Over::Stopped), stopped, None),
            "Cancelled. 5 of 12 done, 1 not known, 6 not sent"
        );
        let done = Tally { done: 12, ..NONE };
        assert_eq!(words(Phase::Over(Over::Done), done, None), "All 12 done");
    }

    #[test]
    fn a_time_is_rounded_up() {
        assert_eq!(time_words(Duration::from_millis(1)), "1 s");
        assert_eq!(time_words(Duration::from_secs(125)), "2:05");
        assert_eq!(time_words(Duration::from_secs(3600)), "1:00:00");
    }

    /// What a worker reports of a step is told before the answer that came
    /// after it.
    #[tokio::test]
    async fn a_report_comes_before_its_answer() {
        let (reports, mut ways) = tokio::sync::mpsc::unbounded_channel();
        let _sent = reports.send((3, Way::Out));
        let mut told = Vec::new();
        let answer = async {
            let _sent = reports.send((3, Way::PutOff));
            7
        };
        let got = with_ways(&mut ways, answer, |new| told.extend(new)).await;
        assert_eq!(got, 7);
        assert_eq!(told, [(3, Way::Out), (3, Way::PutOff)]);
    }
}
