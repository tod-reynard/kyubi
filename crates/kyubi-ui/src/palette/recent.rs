// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The commands run lately from the palette, which it lists first (D334;
//! [verification.md, §100](../../../../docs/verification.md#100-recently-run-commands)).
//! A workspace keeps them for its profile, in memory only: they are written
//! neither to disk nor to the log. This file gives each command a number;
//! what the history holds and where that puts the entries is the core's.

use gpui::Action;
use kyubi_core::recent::{after_run, recent_first};

/// The number of every command that was not run lately. The numbers of those
/// that were are the smallest free ones, so none reaches it.
const NOT_RUN: u32 = u32::MAX;

/// The commands run lately from a workspace's palette.
#[derive(Default)]
pub(crate) struct Recent {
    /// The number of each command in the history. Equal actions, arguments
    /// and all, are one command.
    numbers: Vec<(u32, Box<dyn Action>)>,
    /// The core's history, the newest first.
    history: Vec<u32>,
}

impl Clone for Recent {
    fn clone(&self) -> Self {
        Self {
            numbers: self
                .numbers
                .iter()
                .map(|(number, action)| (*number, action.boxed_clone()))
                .collect(),
            history: self.history.clone(),
        }
    }
}

impl Recent {
    /// The number `action` has while it is in the history.
    fn number(&self, action: &dyn Action) -> Option<u32> {
        self.numbers
            .iter()
            .find(|(_, known)| known.partial_eq(action))
            .map(|(number, _)| *number)
    }

    /// `action` was run from the palette.
    pub(crate) fn ran(&mut self, action: &dyn Action) {
        let number = self.number(action).unwrap_or_else(|| {
            let free = (0..NOT_RUN)
                .find(|n| self.numbers.iter().all(|(taken, _)| taken != n))
                .unwrap_or(NOT_RUN);
            self.numbers.push((free, action.boxed_clone()));
            free
        });
        self.history = after_run(&self.history, number);
        let history = &self.history;
        self.numbers.retain(|(number, _)| history.contains(number));
    }

    /// `entries` in the order the palette lists them before anything is
    /// typed; `action` gives each one's, or none for an entry that never
    /// counts as run.
    pub(super) fn first<T>(
        &self,
        entries: Vec<T>,
        action: impl Fn(&T) -> Option<&dyn Action>,
    ) -> Vec<T> {
        let commands: Vec<u32> = entries
            .iter()
            .map(|entry| {
                action(entry)
                    .and_then(|a| self.number(a))
                    .unwrap_or(NOT_RUN)
            })
            .collect();
        let mut entries: Vec<Option<T>> = entries.into_iter().map(Some).collect();
        recent_first(&commands, &self.history)
            .into_iter()
            .filter_map(|at| entries.get_mut(at).and_then(Option::take))
            .collect()
    }
}
