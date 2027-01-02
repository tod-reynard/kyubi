// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the user waits for on screen, among the tasks once it is slow
//! ([D1367](../../../../../docs/architecture.md#decision-records)).
//!
//! The account says what has gone on for a moment and when it is over
//! (`kyubi_matrix::account::waits`). All of one kind is one task, so that an
//! account whose network is slow has a line for what it loads and not one
//! for each room. It can't be stopped, and leaves the list as it ends: what
//! came of it shows where it was asked for.

use std::collections::{BTreeMap, BTreeSet};

use gpui::Context;
use kyubi_core::tasks::Item;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::waits::{WaitNow, WaitsFor};

use super::super::Workspace;
use super::super::privacy_words::counted;
use super::{About, TasksUi, What};

/// What of one kind is waited for in one account.
#[derive(Clone)]
pub(in crate::workspace) struct Waits {
    what: WaitsFor,
    /// The room of each, by the number the account gave it.
    of: BTreeMap<u64, Option<RoomKey>>,
}

impl Waits {
    /// Its name in a snapshot.
    pub(super) const fn name(&self) -> &'static str {
        match self.what {
            WaitsFor::Messages => "messages_on_screen",
            WaitsFor::Search => "older_search",
            WaitsFor::Join => "join",
        }
    }
}

impl TasksUi {
    /// The actor of account `account` has ended, or the account is removed:
    /// nobody waits for anything there. Whether anybody did.
    pub(super) fn waits_gone(&mut self, account: usize) -> bool {
        let before = self.list.len();
        self.list.retain(|task| {
            task.account != Some(account)
                || task.over.is_some()
                || !matches!(task.what, What::Waits(_))
        });
        self.list.len() != before
    }
}

impl Workspace {
    /// Account `account` says that the user has waited for something for a
    /// moment, or no longer does.
    pub(in crate::workspace) fn wait_heard(
        &mut self,
        account: usize,
        now: WaitNow,
        cx: &mut Context<'_, Self>,
    ) {
        let goes_on = self.tasks.list.iter_mut().find_map(|task| {
            let of_it = task.over.is_none() && task.account == Some(account);
            match &mut task.what {
                What::Waits(waits) if of_it && waits.what == now.what => Some((task.id, waits)),
                _ => None,
            }
        });
        match goes_on {
            Some((_, waits)) if !now.over => {
                waits.of.insert(now.id, now.room);
                self.tasks_moved(cx);
            }
            Some((task, waits)) => {
                if waits.of.len() == 1 && waits.of.contains_key(&now.id) {
                    self.task_heard(task, 0, Item::Done, None, cx);
                } else {
                    waits.of.remove(&now.id);
                    self.tasks_moved(cx);
                }
            }
            None if !now.over => {
                let what = What::Waits(Waits {
                    what: now.what,
                    of: BTreeMap::from([(now.id, now.room)]),
                });
                let _task = self.begin_task(Some(account), what, vec![About::Unnamed], None, cx);
            }
            None => {}
        }
    }

    /// What `waits` of account `account` does, for its line.
    pub(super) fn waits_title(&self, account: Option<usize>, waits: &Waits) -> String {
        let rooms: BTreeSet<RoomKey> = waits.of.values().copied().flatten().collect();
        let unnamed = waits.of.values().filter(|room| room.is_none()).count();
        let place = match (rooms.first(), rooms.len() + unnamed) {
            (Some(room), 1) => self.task_room_name(account, *room),
            (None, 1) => "a room".to_owned(),
            (_, many) => counted(many, "room", "rooms"),
        };
        match waits.what {
            WaitsFor::Messages => format!("Load messages of {place}"),
            WaitsFor::Search => format!("Search older messages of {place}"),
            WaitsFor::Join => format!("Join {place}"),
        }
    }
}
