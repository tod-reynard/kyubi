// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The accounts' own messages that somebody else deleted, in the inbox
//! ([D1081](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, The inbox](../../../../docs/ui-and-keyboard.md#the-inbox);
//! [verification.md §110](../../../../docs/verification.md#110-the-inbox),
//! IB-36 to IB-40).
//!
//! Each account keeps its list (`kyubi_matrix::account::own_deleted`), and
//! [`AccountModel::deleted`](crate::accounts::AccountModel) mirrors it. The
//! core makes entries of it, which stand among the messages whenever the rows
//! are made and are never kept with them. One counts as read once the user
//! opens it, or marks its room read in the inbox; neither sends anything for
//! it.

use std::collections::{HashMap, HashSet};

use gpui::Context;
use kyubi_core::inbox::Note;
use kyubi_core::inbox::deletions::{self, Deletion, runs};
use kyubi_core::inbox::standing::{merged, notes_of};
use kyubi_core::notify::SharedEvent;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::own_deleted::DeletedByOther;

use super::Workspace;
use super::inbox::{NoteText, Place, Says, acct_ref};
use super::people;

/// What the window keeps beside the accounts' lists: the messages whose
/// deletion the user has seen, by their numbers, until the account's list says
/// so.
#[derive(Default)]
pub(super) struct OwnDeletedUi {
    told: HashMap<usize, HashSet<u64>>,
}

impl OwnDeletedUi {
    /// Forgets the removed account `account`.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.told.remove(&account);
    }
}

/// One entry of the inbox, as its row and what opens it need it.
pub(super) struct Standing {
    pub(super) account: usize,
    /// The newest of the messages, to go to.
    pub(super) event: SharedEvent,
    /// All of them, by their numbers.
    events: Vec<u64>,
    pub(super) text: NoteText,
}

/// What a row says after the name of who deleted `count` messages.
fn row_words(newest: &DeletedByOther, count: usize) -> String {
    let what = match count {
        0 | 1 => "deleted your message".to_owned(),
        n => format!("deleted {n} of your messages"),
    };
    match &newest.reason {
        Some(reason) => format!(
            "{what}: \u{201c}{}{}\u{201d}",
            people::plain_name(&reason.text),
            if reason.cut { "\u{2026}" } else { "" }
        ),
        None => format!("{what}: no reason was given"),
    }
}

impl Workspace {
    /// An account's list, whole, as it is now.
    pub(super) fn deletions_told(
        &mut self,
        account: usize,
        list: Vec<DeletedByOther>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(model) = self.accounts.get_mut(account) else {
            return;
        };
        model.deleted = list;
        // What the user saw while the account was paused, or since it wrote
        // this list, it is told again.
        if let Some(told) = self.own_deleted.told.get_mut(&account) {
            let unseen = |event: &u64| {
                let mut list = model.deleted.iter();
                list.any(|held| held.deletion.event == *event && !held.deletion.seen)
            };
            told.retain(unseen);
            let again: Vec<u64> = told.iter().copied().collect();
            for held in &mut model.deleted {
                held.deletion.seen |= again.contains(&held.deletion.event);
            }
            if !again.is_empty() {
                let _paused = model.handle.command(Command::DeletionsSeen(again));
            }
        }
        self.inbox_is_stale();
        self.data_revision += 1;
        cx.notify();
    }

    /// Counts the deletions of `events`, by their numbers, as seen, and tells
    /// `account`. One that is paused is told once it runs again
    /// ([`Self::deletions_told`]).
    pub(super) fn see_deletions(
        &mut self,
        account: usize,
        events: &[u64],
        cx: &mut Context<'_, Self>,
    ) {
        let Some(model) = self.accounts.get_mut(account).filter(|m| !m.removed) else {
            return;
        };
        let mut unseen = Vec::new();
        for held in &mut model.deleted {
            if !held.deletion.seen && events.contains(&held.deletion.event) {
                held.deletion.seen = true;
                unseen.push(held.deletion.event);
            }
        }
        if unseen.is_empty() {
            return;
        }
        let told = self.own_deleted.told.entry(account).or_default();
        told.extend(&unseen);
        let _paused = model.handle.command(Command::DeletionsSeen(unseen));
        self.inbox_is_stale();
        self.data_revision += 1;
        cx.notify();
    }

    /// The messages of a room whose deletion the user has not seen, by their
    /// numbers: what marking it read counts as seen (IB-40).
    pub(super) fn unseen_deletions(&self, (account, room): Place) -> Vec<u64> {
        let Some(model) = self.accounts.get(account).filter(|m| !m.removed) else {
            return Vec::new();
        };
        let list: Vec<Deletion> = model.deleted.iter().map(|held| held.deletion).collect();
        deletions::unseen_in(&list, room.0)
    }

    /// The messages the inbox holds with the entries of all accounts among
    /// them (IB-39), and what the entries are, by their numbers.
    pub(super) fn notes_with_deletions(&mut self) -> (Vec<Note>, HashMap<u64, Standing>) {
        let mut notes = self.inbox.notes().to_vec();
        let mut standing = HashMap::new();
        for (index, model) in self.accounts.iter().enumerate() {
            let Some(acct) = acct_ref(index).filter(|_| !model.removed) else {
                continue;
            };
            // The inbox has numbers of its own for events.
            let list: Vec<Deletion> = model
                .deleted
                .iter()
                .map(|held| Deletion {
                    run: self.inbox.number(held.run),
                    ..held.deletion
                })
                .collect();
            let entries = notes_of(acct, &list);
            for (run, note) in runs(&list).iter().zip(&entries) {
                let mut held = run.places.iter().filter_map(|at| model.deleted.get(*at));
                let Some(newest) = held.next() else { continue };
                let mut events = vec![newest.deletion.event];
                events.extend(held.map(|held| held.deletion.event));
                let text = NoteText::of_others_act(
                    newest.by.name.clone(),
                    newest.by.id.is_some(),
                    row_words(newest, events.len()),
                    Says::Deleted,
                );
                standing.insert(
                    note.event,
                    Standing {
                        account: index,
                        event: newest.event,
                        events,
                        text,
                    },
                );
            }
            notes = merged(notes, &entries);
        }
        (notes, standing)
    }

    /// Counts what the inbox's entry `number` tells as seen.
    pub(super) fn see_standing(&mut self, number: u64, cx: &mut Context<'_, Self>) {
        let Some(entry) = self.inbox.standing(number) else {
            return;
        };
        let (account, events) = (entry.account, entry.events.clone());
        self.see_deletions(account, &events, cx);
    }

    /// [`Self::see_deletions`] of whole rooms.
    pub(super) fn see_deletions_in(&mut self, rooms: &[Place], cx: &mut Context<'_, Self>) {
        for at in rooms {
            let events = self.unseen_deletions(*at);
            self.see_deletions(at.0, &events, cx);
        }
    }
}
