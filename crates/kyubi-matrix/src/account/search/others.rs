// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a search asks the indexes of the profile's other accounts for: the
//! older part of the rooms that one of them fetches for this account
//! ([D895](../../../../../docs/architecture.md#decision-records); section 192 of
//! verification.md, points 6 and 7).
//!
//! What comes from there is shown as the searching account's own: it could
//! have fetched the same itself, and opens it by itself.

use std::collections::HashMap;
use std::time::Duration;

use kyubi_core::history::shared::{Keeper, asks, fetched_once, heard_until, takes, together};
use kyubi_core::message_index::Held;
use kyubi_core::message_search::{Hit, hit_put, reads_senders};
use matrix_sdk::RoomState;
use matrix_sdk::ruma::OwnedRoomId;
use tokio::sync::mpsc;

use super::super::message_index::lines::Holds;
use super::super::message_index::table::{self, FoundRow, Looked, Older, Query};
use super::super::message_index::{IndexError, MessageIndex, now_ms};
use super::super::shared_rooms::{Board, stands};
use super::{Asked, RESULTS, Task};
use crate::log_events;
use crate::storage::AcctId;

/// Who keeps the older messages of the rooms of a search, as it began.
#[derive(Default)]
pub(super) struct Keepers {
    board: Board,
    rooms: HashMap<OwnedRoomId, Keeper>,
    /// What this account would have deleted of each for its age.
    cuts: HashMap<OwnedRoomId, u64>,
}

impl Keepers {
    /// What the own index is asked beside the query.
    pub(super) fn asks(&self) -> table::Asks {
        table::Asks::Own(self.cuts.clone())
    }
}

impl Task {
    /// Finds out which of `rooms` another account keeps, before the own index
    /// is looked through. A room is looked at as it is now: the board may not
    /// have heard yet that it was closed or encrypted, or left.
    pub(super) async fn keepers(&self, rooms: &[OwnedRoomId]) -> Keepers {
        let Some((own, indexes)) = &self.shares else {
            return Keepers::default();
        };
        let to_run = indexes.to_run().await;
        if to_run.len() < 2 {
            return Keepers::default();
        }
        let mut keepers = Keepers {
            board: indexes.board().clone(),
            ..Keepers::default()
        };
        let now = now_ms();
        for room in rooms {
            let Some(known) = self.client.get_room(room) else {
                continue;
            };
            let (encrypted, open) = stands(&known);
            if known.state() != RoomState::Joined || !fetched_once(encrypted, open, false) {
                continue;
            }
            // Whom it would wait for has nothing to be asked for either.
            let keeper = keepers.board.keeper(*own, room, &to_run, Duration::MAX);
            let Some(cut_ms) = keepers.board.cut_ms(*own, room, now) else {
                continue;
            };
            if matches!(keeper, Keeper::Other(_)) {
                keepers.rooms.insert(room.clone(), keeper);
                keepers.cuts.insert(room.clone(), cut_ms);
            }
        }
        keepers
    }

    /// Looks for `query` in the other indexes, in those of `rooms` that they
    /// keep; puts what they have into `looked`, which the own one answered,
    /// and what can be claimed then. `false` when the search is no longer
    /// wanted.
    pub(super) async fn look_elsewhere(
        &mut self,
        keepers: &Keepers,
        rooms: &[OwnedRoomId],
        query: &Query,
        looked: &mut Looked,
        waits: &mpsc::UnboundedReceiver<Asked>,
    ) -> Result<bool, IndexError> {
        let mut asked: HashMap<u128, HashMap<OwnedRoomId, Older>> = HashMap::new();
        for (room, older) in std::mem::take(&mut looked.older) {
            // The own index keeps it, and the account was in it just now.
            let keeper = keepers.rooms.get(&room).copied();
            if let Some(acct) = asks(true, true, keeper.unwrap_or(Keeper::Own)) {
                asked.entry(acct).or_default().insert(room, older);
            }
        }
        for (acct, older) in asked {
            let Some(index) = keepers.board.index(AcctId::from_u128(acct)) else {
                continue;
            };
            let theirs = self.ask_one(&index, &older, query, looked.last, waits);
            let theirs = match theirs.await {
                Ok(Some(theirs)) => theirs,
                Ok(None) => return Ok(false),
                Err(IndexError) => {
                    // What the own index has is claimed, and no more.
                    tracing::warn!(name: log_events::ACCOUNT_SEARCH_FAILED, stage = "other", why = "index");
                    continue;
                }
            };
            for (room, hold) in rooms.iter().zip(&mut looked.holds) {
                let Some((older, lent)) = older.get(room).zip(theirs.lent.get(room)) else {
                    continue;
                };
                let (synced_ms, transit_ms) = (lent.synced_ms, keepers.board.transit_ms());
                let until_ms = heard_until(theirs.lacks, synced_ms, theirs.heard_ms, transit_ms);
                let cover = together(older.cover, lent.cover, until_ms, older.cut_ms);
                *hold = match *hold {
                    Holds::Since(_) => Holds::Since(cover),
                    Holds::GivenUp(_) => Holds::GivenUp(cover),
                    unknown => unknown,
                };
            }
            join(looked, theirs);
        }
        Ok(true)
    }

    /// Looks in the index of one other account, for what the own one lacked
    /// when its last event was `last`. What this account knows better is left
    /// out.
    async fn ask_one(
        &mut self,
        index: &MessageIndex,
        older: &HashMap<OwnedRoomId, Older>,
        query: &Query,
        last: i64,
        waits: &mpsc::UnboundedReceiver<Asked>,
    ) -> Result<Option<Looked>, IndexError> {
        let rooms: Vec<OwnedRoomId> = older.keys().cloned().collect();
        let mut senders = HashMap::new();
        if reads_senders(&query.words) {
            for (room, user) in index.senders(rooms.clone()).await? {
                let (_, marks) = self.sender(&room, &user).await;
                senders.insert((room, user), marks.clone());
            }
        }
        let query = Query {
            rooms,
            asks: table::Asks::Other(older.clone()),
            words: query.words.clone(),
            narrows: query.narrows,
            stretch: query.stretch,
            senders,
            ignored: query.ignored.clone(),
        };
        let Some(mut theirs) = super::look_in(index, query, waits).await? else {
            return Ok(None);
        };
        let mut events: Vec<(OwnedRoomId, String)> = theirs
            .rows
            .iter()
            .map(|row| (row.room.clone(), row.event.to_string()))
            .collect();
        let found = events.len();
        let there = index.holdings(events.clone()).await?;
        // Their edits too: this account may know that one was deleted.
        for (row, there) in theirs.rows.iter().zip(&there) {
            events.extend(
                there
                    .edits
                    .iter()
                    .map(|edit| (row.room.clone(), edit.clone())),
            );
        }
        let mut here = self.index.holdings(events).await?.into_iter();
        let messages: Vec<table::Holding> = here.by_ref().take(found).collect();
        let shown = |(here, there): (&table::Holding, &table::Holding), edits: Vec<Held>| {
            // One that went from there since is not shown either.
            let edited = there.held != Held::Read
                || !here.edits.is_subset(&there.edits)
                || edits.contains(&Held::Gone);
            takes(here.held, here.id > last, edited, there.withheld)
        };
        let mut rows = Vec::with_capacity(found);
        let both = messages.iter().zip(&there);
        for (row, both) in std::mem::take(&mut theirs.rows).into_iter().zip(both) {
            let edits = here.by_ref().take(both.1.edits.len());
            if shown(both, edits.map(|edit| edit.held).collect()) {
                rows.push(row);
            }
        }
        theirs.found = theirs
            .found
            .saturating_sub(found.saturating_sub(rows.len()));
        theirs.rows = rows;
        Ok(Some(theirs))
    }
}

/// Puts what another index has to what is found already: the newest of both.
fn join(looked: &mut Looked, theirs: Looked) {
    looked.found += theirs.found;
    looked.looked += theirs.looked;
    looked.oldest = match (looked.oldest, theirs.oldest) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    let mut rows: Vec<Option<FoundRow>> = std::mem::take(&mut looked.rows)
        .into_iter()
        .chain(theirs.rows)
        .map(Some)
        .collect();
    let mut hits = Vec::new();
    // Of two at one moment the greater number comes first: the one before.
    for (row, message) in rows.iter().flatten().zip((0..=u64::MAX).rev()) {
        let time = row.time;
        hit_put(&mut hits, Hit { time, message }, RESULTS);
    }
    looked.rows = hits
        .iter()
        .filter_map(|hit| {
            let at = usize::try_from(u64::MAX - hit.message).ok()?;
            rows.get_mut(at)?.take()
        })
        .collect();
}
