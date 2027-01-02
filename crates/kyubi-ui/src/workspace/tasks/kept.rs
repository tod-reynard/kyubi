// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The commands on several people or rooms that a quit, a crash or a
//! disconnected profile cuts off
//! ([D682](../../../../../docs/architecture.md#decision-records)): written to
//! the profile's entry of the sealed session file while they go on, and
//! listed again as cut off when it is read.
//!
//! Each change of a step is written as soon as the last write is done, not
//! once the window has been still for a second as the layout is: a step whose
//! request went out must not come back as one that was never sent. So at a
//! quit and a disconnect the tasks are ended first
//! ([`Workspace::cut_tasks`]) and written then. Between a request and the end
//! of its write a crash can still have that effect.
//!
//! What is read back names people and rooms by their IDs until the account
//! says which rooms it has ([`KeptStep`]). Nothing is sent for it: "Go on
//! with the rest" opens the command's own question, whose answer begins a new
//! task. Which tasks are kept, and how a step stands after a restart, are the
//! core's (BT-5, BT-17).

use std::collections::{BTreeSet, HashMap};

use gpui::Context;
use kyubi_core::moderation::Act;
use kyubi_core::tasks::{Item, Kind, Over, Phase, Work, kept};
use kyubi_matrix::account::rows::{RoomKey, UserKey};
use kyubi_matrix::account::saved::SavedId;
use kyubi_matrix::reason::Reason;

use super::super::acting::Target;
use super::super::room_commands::{self, Which};
use super::super::session::manager;
use super::super::session_file::{ActFile, Id, KeptTasks, StepFile, TaskFile};
use super::super::session_plan::Saving;
use super::{About, Step, Task, TasksUi, What, Workspace};

/// Why a step of a room that the account no longer has cannot be asked about.
const GONE: &str = "The account is not in this room any more";

/// Whom or what a step that was read back is about, while the account has not
/// said that it has the room.
pub(in super::super) struct KeptStep {
    pub(super) room: SavedId,
    pub(super) user: Option<SavedId>,
    /// What the person, or else the room, was called.
    pub(super) name: Option<String>,
    /// Whether the account has said that it does not have the room.
    pub(super) gone: bool,
}

impl KeptStep {
    /// Why it cannot be asked about, where that is known.
    pub(super) fn gone_words(&self) -> Option<&'static str> {
        self.gone.then_some(GONE)
    }
}

/// How each step of the tasks that are kept stood when they were last handed
/// to the writer.
type Written = Vec<(u64, Vec<Item>)>;

/// The writing of the tasks that are kept.
#[derive(Default)]
pub(super) struct Keeping {
    written: Written,
    /// The write under way.
    writing: Option<gpui::Task<()>>,
    /// Whether something changed since it began.
    again: bool,
    /// The accounts that were asked for names and have not answered.
    asked: BTreeSet<usize>,
}

impl Task {
    fn is_kept(&self) -> bool {
        // What is unread is still unread at the next start (D1082), and a
        // list that is not there can be asked for again (D1270).
        // And a room that is half upgraded says so itself (D1266).
        !matches!(
            self.what,
            What::Read | What::Look | What::Members | What::Upgrade { .. }
        ) && kept(self.what.kind(), self.steps.len(), self.phase())
    }

    /// The step that is read back at `at`, which the account has not answered
    /// for.
    fn waits_for(&self) -> impl Iterator<Item = &KeptStep> {
        self.steps.iter().filter_map(|step| match &step.about {
            About::Kept(kept) if !kept.gone => Some(kept),
            _ => None,
        })
    }

    /// Whether the account has yet to say which of its rooms it has.
    pub(super) fn waits_for_rooms(&self) -> bool {
        self.waits_for().next().is_some()
    }
}

impl TasksUi {
    fn to_keep(&self) -> Written {
        let kept = self.list.iter().filter(|task| task.is_kept());
        kept.map(|task| {
            let items = 0..task.steps.len();
            (task.id, items.filter_map(|at| task.work.item(at)).collect())
        })
        .collect()
    }

    /// Whether an account has yet to say which rooms of a task it has.
    pub(in super::super) fn waits_for_rooms(&self) -> bool {
        self.list.iter().any(Task::waits_for_rooms)
    }

    /// The rooms and the people that the accounts are asked to find, by
    /// account.
    pub(in super::super) fn finds(&self) -> Vec<(usize, Vec<SavedId>, Vec<SavedId>)> {
        let mut asks = Vec::new();
        for task in &self.list {
            let Some(account) = task.account.filter(|_| task.waits_for_rooms()) else {
                continue;
            };
            let rooms: BTreeSet<&SavedId> = task.waits_for().map(|kept| &kept.room).collect();
            let people: BTreeSet<&SavedId> =
                task.waits_for().filter_map(|k| k.user.as_ref()).collect();
            asks.push((
                account,
                rooms.into_iter().cloned().collect(),
                people.into_iter().cloned().collect(),
            ));
        }
        asks
    }

    /// The rooms and the people of the tasks that are kept, by account, which
    /// the file names by their IDs.
    pub(in super::super) fn keys(&self) -> Vec<(usize, BTreeSet<RoomKey>, BTreeSet<UserKey>)> {
        let kept = self.list.iter().filter(|task| task.is_kept());
        kept.filter_map(|task| {
            let (mut rooms, mut people) = (BTreeSet::new(), BTreeSet::new());
            for step in &task.steps {
                match &step.about {
                    About::Person(target) => {
                        rooms.insert(target.room);
                        people.insert(target.user);
                    }
                    About::Room(Which::Room(room)) => {
                        rooms.insert(*room);
                    }
                    _ => {}
                }
            }
            Some((task.account?, rooms, people))
        })
        .collect()
    }
}

/// What a kept command does; none where its steps are not what it acts on.
fn what_of(file: &TaskFile) -> Option<What> {
    let reason = file.reason.as_deref().and_then(Reason::given);
    let people = |act| What::People {
        act,
        reason: reason.clone(),
        pattern: file.pattern,
        unshared: file.unshared,
        answers: file.answers,
    };
    let rooms = |act| What::Rooms {
        act,
        reason: reason.clone(),
    };
    let what = match &file.act {
        ActFile::Invite => people(Act::Invite),
        ActFile::Remove => people(Act::Remove),
        ActFile::Ban => people(Act::Ban),
        ActFile::Unban => people(Act::Unban),
        ActFile::SetLevel(level) => people(Act::SetLevel(*level)),
        ActFile::Join => rooms(room_commands::Act::Join),
        ActFile::Leave => rooms(room_commands::Act::Leave),
        ActFile::Topic(topic) => rooms(room_commands::Act::Topic(topic.clone())),
        ActFile::Name(name) => rooms(room_commands::Act::Name(name.clone())),
    };
    let on_people = what.kind() == Kind::People;
    let fits = |step: &StepFile| step.user.is_some() == on_people;
    file.steps.iter().all(fits).then_some(what)
}

impl Step {
    fn read_back(file: StepFile) -> Self {
        let about = match (file.link, file.user) {
            (Some(href), None) => About::Room(Which::Link {
                href,
                address: file.room.0,
            }),
            (_, user) => About::Kept(KeptStep {
                room: SavedId::new(file.room.0),
                user: user.map(|user| SavedId::new(user.0)),
                name: file.name,
                gone: false,
            }),
        };
        Self {
            about,
            why: file.why,
        }
    }
}

impl Workspace {
    /// Has the tasks that are kept written, where one of them changed.
    pub(in super::super) fn keep_tasks(&mut self, cx: &mut Context<'_, Self>) {
        let now = self.tasks.to_keep();
        if now != self.tasks.keeping.written {
            self.tasks.keeping.written = now;
            self.write_tasks(cx);
        }
    }

    /// Writes the tasks with the names at hand, and again where one changes
    /// meanwhile. An account that has not named all of a task's rooms and
    /// people is asked to, and the task is in the file once it has; the
    /// others' do not wait for it.
    fn write_tasks(&mut self, cx: &mut Context<'_, Self>) {
        if self.session.saving != Saving::On {
            return;
        }
        let Some(manager) = manager(cx) else {
            return;
        };
        self.ask_task_names(cx);
        if self.tasks.keeping.writing.is_some() {
            self.tasks.keeping.again = true;
            return;
        }
        let Some(bytes) = self.session_bytes() else {
            return;
        };
        let written = manager.save_window_layouts(bytes);
        self.tasks.keeping.writing = Some(cx.spawn(async move |this, cx| {
            let _written = written.await;
            let _gone = this.update(cx, |this, cx| {
                this.tasks.keeping.writing = None;
                if std::mem::take(&mut this.tasks.keeping.again) {
                    this.write_tasks(cx);
                }
            });
        }));
    }

    /// Asks each account for the names its tasks lack, unless it has yet to
    /// answer the last time.
    fn ask_task_names(&mut self, cx: &mut Context<'_, Self>) {
        let mut asks = self.unnamed_in_tasks();
        asks.retain(|ask| !self.tasks.keeping.asked.contains(&ask.account()));
        for (ask, answer) in self.send_asks(asks) {
            self.tasks.keeping.asked.insert(ask.account());
            cx.spawn(async move |this, cx| {
                let names = answer.await.unwrap_or_default();
                let _gone = this.update(cx, |this, cx| {
                    this.tasks.keeping.asked.remove(&ask.account());
                    // One that names nothing is not asked again until a task
                    // changes.
                    if this.take_names(vec![(ask, names)]) {
                        this.write_tasks(cx);
                    }
                });
            })
            .detach();
        }
    }

    /// The file form of the tasks that are kept.
    pub(in super::super) fn kept_tasks(&self) -> KeptTasks {
        let kept = self.tasks.list.iter().filter(|task| task.is_kept());
        KeptTasks(kept.filter_map(|task| self.task_file(task)).collect())
    }

    /// The file form of `task`; none where an account has not named all its
    /// rooms and people yet.
    fn task_file(&self, task: &Task) -> Option<TaskFile> {
        let account = task.account?;
        let (act, reason, pattern, unshared, answers) = match &task.what {
            What::People {
                act,
                reason,
                pattern,
                unshared,
                answers,
            } => (ActFile::from(*act), reason, *pattern, *unshared, *answers),
            What::Rooms { act, reason } => {
                let act = match act {
                    room_commands::Act::Join => ActFile::Join,
                    room_commands::Act::Leave => ActFile::Leave,
                    room_commands::Act::Topic(topic) => ActFile::Topic(topic.clone()),
                    room_commands::Act::Name(name) => ActFile::Name(name.clone()),
                };
                (act, reason, false, false, false)
            }
            What::Messages { .. }
            | What::LookFor(_)
            | What::OnMessages { .. }
            | What::Read
            | What::Look
            | What::Settings(_)
            | What::Upgrade { .. }
            | What::Several(_)
            | What::Broadcast { .. }
            | What::Save { .. }
            | What::Images(_)
            | What::Watched(_)
            | What::Waits(_)
            | What::Members
            | What::Fetch(_)
            // The send queue keeps it.
            | What::Upload(_)
            // The account keeps this itself, and goes on by itself.
            | What::Ahead { .. } => {
                return None;
            }
        };
        let steps = task.steps.iter().enumerate();
        Some(TaskFile {
            account: self.acct_name(account)?,
            act,
            reason: reason.as_ref().map(|reason| reason.text().to_owned()),
            pattern,
            unshared,
            answers,
            steps: steps
                .map(|(at, step)| self.step_file(account, step, task.work.item(at)?))
                .collect::<Option<_>>()?,
        })
    }

    fn step_file(&self, account: usize, step: &Step, item: Item) -> Option<StepFile> {
        let id = |saved: &SavedId| Id(saved.as_str().to_owned());
        let room = |room| self.session.room_name(account, room).map(id);
        let (room, link, user, name) = match &step.about {
            About::Person(target) => (
                room(target.room)?,
                None,
                Some(id(self.session.person_name(account, target.user)?)),
                target.name.clone(),
            ),
            About::Room(Which::Room(key)) => {
                let entry = Self::timeline_entry(self.accounts.get(account)?, *key);
                (room(*key)?, None, None, entry.map(|e| e.name.clone()))
            }
            About::Room(Which::Link { href, address }) => {
                (Id(address.clone()), Some(href.clone()), None, None)
            }
            About::Kept(kept) => (
                id(&kept.room),
                None,
                kept.user.as_ref().map(id),
                kept.name.clone(),
            ),
            About::Message(_)
            | About::OneMessage(_)
            | About::Setting(..)
            | About::Sent { .. }
            | About::Fetched { .. }
            | About::Unnamed => {
                return None;
            }
        };
        Some(StepFile {
            item,
            room,
            link,
            user,
            name,
            why: step.why.clone(),
        })
    }

    /// Lists the commands that were cut off before the file was read, those of
    /// the accounts that are at home here.
    pub(in super::super) fn tasks_read(&mut self, files: KeptTasks, cx: &mut Context<'_, Self>) {
        let mut accounts = HashMap::new();
        for at in self.nav_accounts() {
            if let Some(acct) = self.acct_name(at) {
                accounts.insert(acct, at);
            }
        }
        let began = self.tasks_now(cx);
        for file in files.0 {
            let Some(account) = accounts.get(&file.account).copied() else {
                continue;
            };
            let Some(what) = what_of(&file) else {
                continue;
            };
            let items: Vec<Item> = file.steps.iter().map(|step| step.item).collect();
            let work = Work::cut_off(what.kind(), &items);
            self.tasks.last += 1;
            let task = Task {
                id: self.tasks.last,
                account: Some(account),
                what,
                steps: file.steps.into_iter().map(Step::read_back).collect(),
                work,
                stopper: None,
                images: 0,
                began,
                over: Some((began, Over::Cut)),
                seen: false,
                open: false,
                read_back: true,
            };
            // One whose last answer came just before the end is over.
            if task.phase() == Phase::Over(Over::Cut) && task.is_kept() {
                self.tasks.list.push(task);
            }
        }
        self.tasks_moved(cx);
    }

    /// Account `account` has said which of its rooms it has: the steps in
    /// those can be asked about, and the others say why not.
    pub(in super::super) fn tasks_found(
        &mut self,
        account: usize,
        rooms: &HashMap<&str, Option<RoomKey>>,
        people: &HashMap<&str, Option<UserKey>>,
    ) {
        let own = |task: &&mut Task| task.account == Some(account);
        for step in self
            .tasks
            .list
            .iter_mut()
            .filter(own)
            .flat_map(|task| &mut task.steps)
        {
            let About::Kept(kept) = &mut step.about else {
                continue;
            };
            // One that the question did not name has no answer here.
            let Some(room) = rooms.get(kept.room.as_str()).copied() else {
                continue;
            };
            let user = match &kept.user {
                None => None,
                Some(user) => match people.get(user.as_str()) {
                    None => continue,
                    Some(found) => Some((user, *found)),
                },
            };
            let about = match (room, user) {
                (Some(room), None) => About::Room(Which::Room(room)),
                (Some(room), Some((id, Some(user)))) => {
                    self.session.person_is(account, user, id.clone());
                    About::Person(Target {
                        room,
                        user,
                        name: kept.name.take(),
                        id: Some(id.as_str().to_owned()),
                    })
                }
                _ => {
                    kept.gone = true;
                    continue;
                }
            };
            if let Some(room) = room {
                self.session.room_is(account, room, kept.room.clone());
            }
            step.about = about;
        }
    }
}
