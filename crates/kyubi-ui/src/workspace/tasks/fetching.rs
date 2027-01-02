// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fetching of an account's old messages among the tasks
//! ([D683, D893](../../../../../docs/architecture.md#decision-records)).
//!
//! The account's actor fetches by itself (`kyubi_matrix::account::history`)
//! and says where it stands. This turns that into one task for the account,
//! whose steps are the rooms, and what the user does to the task into a
//! [`HistoryCommand`]. The task begins when a room has more to fetch, and is
//! gone soon after nothing has: it is quiet (BT-16). It is not kept over a
//! restart, since the fetching keeps its own place, and the user's pause.

use std::collections::{BTreeMap, HashMap};

use gpui::{BorrowAppContext as _, Context};
use kyubi_core::tasks::{Item, Phase, on_list};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::history::{HistoryCommand, HistoryNow, HistoryStands, RoomHistory};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::edit::EditOp;
use kyubi_settings::write::{Edit, Target};
use serde_json::Value;

use super::super::Workspace;
use super::super::labels::moment;
use super::super::status::StatusLine;
use super::super::zoom::held_by;
use super::{About, Task, TasksUi, What};
use crate::settings::SettingsGlobal;

/// The setting of how far back rooms are fetched, and its value for an
/// account whose fetching was cancelled.
const HISTORY: (&str, &str) = ("messages.search.history", "arriving");

/// What is said of a cancel, whose task leaves the list at once.
const CANCELLED: &str =
    "Old messages of this account are not fetched any more; what was fetched stays";

/// How the fetching of an account stands, for its task.
#[derive(Default)]
pub(in crate::workspace) struct Fetching {
    pub(super) stands: HistoryStands,
    /// Whether the user has just paused it, or gone on, and the account has
    /// not said yet that it does: what it said before that is out of date.
    asked: Option<bool>,
    /// The rooms that were finished and have more to fetch again, and since
    /// when nothing is missing there: they are for the next task (section 138
    /// of verification.md).
    again: BTreeMap<RoomKey, u64>,
}

impl Fetching {
    /// Why nothing comes, where that is not the user's own pause.
    pub(super) const fn waits_for(&self) -> Option<&'static str> {
        match self.stands {
            HistoryStands::Offline => Some("Waits for the connection"),
            HistoryStands::Full => Some("The space for old messages is used up"),
            _ => None,
        }
    }
}

/// How far back a room is fetched, for its step.
pub(super) fn reached_words(since_ms: u64) -> Option<String> {
    let at = moment(since_ms)?;
    let (day, _minute) = at.split_once(' ')?;
    Some(format!("Fetched back to {day}"))
}

impl TasksUi {
    /// The fetching task of account `account` that goes on.
    fn fetching(&mut self, account: usize) -> Option<&mut Task> {
        self.list.iter_mut().find(|task| {
            task.over.is_none()
                && task.account == Some(account)
                && matches!(task.what, What::Fetch(_))
        })
    }

    /// Takes the fetching of account `account` off the list; whether it was
    /// there.
    fn drop_fetching(&mut self, account: usize) -> bool {
        let before = self.list.len();
        self.list
            .retain(|task| task.account != Some(account) || !matches!(task.what, What::Fetch(_)));
        self.list.len() != before
    }

    /// The actor of account `account` has ended, or the account is removed:
    /// its fetching leaves the list, and what was asked of it is forgotten.
    /// Whether it was there.
    pub(super) fn fetching_gone(&mut self, account: usize) -> bool {
        self.cancels.remove(&account);
        self.drop_fetching(account)
    }
}

impl Workspace {
    /// Account `account` says what changed about the fetching of its old
    /// messages.
    pub(in crate::workspace) fn history_heard(
        &mut self,
        account: usize,
        now: HistoryNow,
        cx: &mut Context<'_, Self>,
    ) {
        let HistoryNow {
            stands,
            rooms,
            cancels,
        } = now;
        if self
            .tasks
            .cancels
            .get(&account)
            .is_some_and(|sent| cancels < *sent)
        {
            return;
        }
        // Nothing was chosen, or nothing is known yet.
        if matches!(stands, HistoryStands::Unknown | HistoryStands::Unasked) {
            self.tasks.drop_fetching(account);
            return self.tasks_moved(cx);
        }
        let since: Vec<(RoomKey, u64)> = rooms
            .iter()
            .filter_map(|(room, how)| match how {
                RoomHistory::Since(ms) => Some((*room, *ms)),
                _ => None,
            })
            .collect();
        // Where all is done nothing is fetched, whatever is missing.
        let done = matches!(stands, HistoryStands::Done | HistoryStands::Trimmed);
        let Some(id) = self.fetching_goes_on(account, &since, done, cx) else {
            return;
        };
        self.fetching_stands(account, stands);
        self.fetching_ended(account, &rooms);
        self.task_moved(id, cx);
        if !done {
            self.fetch_again(account, id, cx);
        }
    }

    /// Once task `id`, which fetched for account `account`, is over, begins
    /// another with the rooms that were finished in it and have more to fetch
    /// again.
    fn fetch_again(&mut self, account: usize, id: u64, cx: &mut Context<'_, Self>) {
        let Some(task) = self.tasks.task_mut(id).filter(|task| task.over.is_some()) else {
            return;
        };
        let What::Fetch(fetching) = &mut task.what else {
            return;
        };
        let (stands, asked) = (fetching.stands, fetching.asked);
        let again: Vec<(RoomKey, u64)> = std::mem::take(&mut fetching.again).into_iter().collect();
        let Some(id) = self.fetching_goes_on(account, &again, false, cx) else {
            return;
        };
        if let Some(task) = self.tasks.fetching(account)
            && let What::Fetch(fetching) = &mut task.what
        {
            fetching.asked = asked;
            if asked == Some(true) {
                let _taken = task.work.hold();
            }
        }
        self.fetching_stands(account, stands);
        self.task_moved(id, cx);
    }

    /// The fetching task of account `account` with the rooms `since`, which
    /// have more to fetch; a new one where none goes on, unless all is `done`.
    /// None where nothing is to be fetched.
    fn fetching_goes_on(
        &mut self,
        account: usize,
        since: &[(RoomKey, u64)],
        done: bool,
        cx: &mut Context<'_, Self>,
    ) -> Option<u64> {
        let about = |(room, ms): &(RoomKey, u64)| About::Fetched {
            room: *room,
            since_ms: *ms,
        };
        if let Some(task) = self.tasks.fetching(account) {
            let mut had: HashMap<RoomKey, (bool, &mut u64)> = HashMap::new();
            for (at, step) in task.steps.iter_mut().enumerate() {
                if let About::Fetched { room, since_ms } = &mut step.about {
                    let finished = task.work.item(at) == Some(Item::Done);
                    had.insert(*room, (finished, since_ms));
                }
            }
            let mut again = Vec::new();
            let mut new = Vec::new();
            for room in since {
                match had.get_mut(&room.0) {
                    Some((true, _)) => again.push(*room),
                    Some((false, since_ms)) => **since_ms = room.1,
                    None => new.push(about(room)),
                }
            }
            drop(had);
            if let What::Fetch(fetching) = &mut task.what {
                fetching.again.extend(again);
            }
            if new.is_empty() || task.work.more(new.len()) {
                task.steps.extend(new.into_iter().map(super::Step::of));
            }
            return Some(task.id);
        }
        if since.is_empty() || done {
            return None;
        }
        self.tasks.drop_fetching(account);
        let steps = since.iter().map(about).collect();
        let what = What::Fetch(Fetching::default());
        Some(self.begin_task(Some(account), what, steps, None, cx))
    }

    /// Has the fetching task of account `account` stand as the account says.
    fn fetching_stands(&mut self, account: usize, stands: HistoryStands) {
        let Some(task) = self.tasks.fetching(account) else {
            return;
        };
        let paused = stands == HistoryStands::Paused;
        if let What::Fetch(fetching) = &mut task.what {
            fetching.stands = stands;
            if fetching.asked.is_some_and(|asked| asked != paused) {
                return;
            }
            fetching.asked = None;
        }
        // Nothing changes where it stands so already.
        let _taken = if paused {
            task.work.hold()
        } else {
            task.work.go_on()
        };
    }

    /// Notes the rooms of account `account` of which no more is fetched.
    fn fetching_ended(&mut self, account: usize, rooms: &[(RoomKey, RoomHistory)]) {
        let Some(task) = self.tasks.fetching(account) else {
            return;
        };
        let ended: HashMap<RoomKey, Option<&str>> = rooms
            .iter()
            .filter_map(|(room, how)| {
                let why = match how {
                    RoomHistory::Since(_) => return None,
                    RoomHistory::Done => None,
                    RoomHistory::Ended => Some("The homeserver gives no more"),
                    RoomHistory::Refused => Some("The homeserver refuses it"),
                };
                Some((*room, why))
            })
            .collect();
        if let What::Fetch(fetching) = &mut task.what {
            fetching.again.retain(|room, _| !ended.contains_key(room));
        }
        for (at, step) in task.steps.iter_mut().enumerate() {
            if let About::Fetched { room, .. } = &step.about
                && let Some(why) = ended.get(room)
                && task.work.hear(at, Item::Done)
            {
                step.why = why.map(str::to_owned);
            }
        }
    }

    /// The user paused task `id`, which fetches, or goes on with it.
    pub(super) fn hold_fetching(&mut self, id: u64, held: bool) {
        let Some(task) = self.tasks.task_mut(id) else {
            return;
        };
        let (What::Fetch(fetching), Some(account)) = (&mut task.what, task.account) else {
            return;
        };
        fetching.asked = Some(held);
        let command = if held {
            HistoryCommand::Pause
        } else {
            HistoryCommand::GoOn
        };
        let _taken = self.ask_history(account, command);
    }

    /// The user cancelled task `id`, which fetches: the account keeps what it
    /// has and only what arrives from now on (D683).
    pub(super) fn end_fetching(&mut self, id: u64, cx: &mut Context<'_, Self>) {
        let Some(task) = self.tasks.task_mut(id) else {
            return;
        };
        let Some(account) = task.account else {
            return;
        };
        for at in 0..task.steps.len() {
            let _was_waiting = task.work.hear(at, Item::NotSent);
        }
        if self.ask_history(account, HistoryCommand::Cancel) {
            let sent = self.tasks.cancels.entry(account).or_default();
            *sent = sent.saturating_add(1);
        }
        self.status = Some(match self.keep_only_what_arrives(account, cx) {
            Ok(()) => CANCELLED.into(),
            Err(why) => StatusLine::failed(format!(
                "Old messages of this account are not fetched any more, but {} was not saved: {why}",
                HISTORY.0
            )),
        });
    }

    /// Whether the account's actor was still there to take it. One that has
    /// ended fetches nothing.
    fn ask_history(&self, account: usize, command: HistoryCommand) -> bool {
        let model = self.accounts.get(account);
        model.is_some_and(|m| m.handle.command(Command::History(command)).is_ok())
    }

    /// Sets account `account` to fetch nothing old.
    fn keep_only_what_arrives(
        &mut self,
        account: usize,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), String> {
        let of = self.accounts.get(account);
        let of = of.map(|model| (model.acct.to_string(), model.profile.clone()));
        let (Some((acct, profile)), true) = (of, cx.has_global::<SettingsGlobal>()) else {
            return Err("there are no settings to write".to_owned());
        };
        // It would change nothing. The account holds to the cancel by itself.
        let holder = held_by(&cx.global::<SettingsGlobal>().0, &profile, HISTORY.0);
        if let Some(holder) = holder {
            return Err(format!("{holder} holds it"));
        }
        let edit = Edit {
            target: Target::Account(acct),
            condition: None,
            key: HISTORY.0.to_owned(),
            op: EditOp::Set(Value::from(HISTORY.1)),
        };
        cx.update_global::<SettingsGlobal, _>(|settings, _| settings.0.write(&edit))
            .map_err(|why| why.to_string())?;
        self.settings_written_elsewhere(cx);
        Ok(())
    }

    /// The listed task that fetches the old messages of account `account`,
    /// for a view that leads to it with `tasks::Select`.
    pub(in crate::workspace) fn fetching_task(&self, account: usize) -> Option<u64> {
        let fetches = |task: &&Task| {
            task.account == Some(account)
                && matches!(task.what, What::Fetch(_))
                && !matches!(task.phase(), Phase::Over(_))
                && on_list(
                    task.entry(self.tasks.limits),
                    self.tasks.limits,
                    self.tasks.now,
                )
        };
        self.tasks.list.iter().find(fetches).map(|task| task.id)
    }
}
