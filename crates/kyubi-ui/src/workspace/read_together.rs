// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! One message that several accounts of the window have, in the window
//! ([D1249](../../../../docs/architecture.md#decision-records)).
//!
//! What an account has read goes to the other accounts of its window, which
//! are those of one profile, and each of them decides by its own setting and
//! its own events what it counts as read (`kyubi_matrix`'s
//! `account/read_together.rs`). The window only hands it on, in memory. An
//! account that is started or changes its connection later is handed the
//! latest of it again.
//!
//! Where a homeserver is told as well, each account waits by the core's
//! `fan_out_schedule`, drawn anew each time, so that no two of them tell at
//! one moment (D11, TM-1 to TM-4). Without a seed an account is told of
//! nothing.
//!
//! An entry of the inbox stands under one account (IB-2). It shows who else
//! has the message, and can be opened in each of them.

use std::time::Duration;

use gpui::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div,
};
use kyubi_core::key_pool::AcctId;
use kyubi_core::timing::{Draw, GapBounds, fan_out_schedule};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::read_together::{ReadElsewhere, ReadThere};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::key_pool::{FAN_OUT_MAX_GAP_MS, FAN_OUT_MIN_GAP_MS};

use super::Workspace;
use super::inbox::{Line, Place};
use super::landing::{self, Way};
use crate::theme::scaled;

/// Of so many rooms and threads, the latest, the window keeps what was read,
/// for the accounts that start later.
const KEPT: usize = 64;

/// Why a row cannot be opened in another account.
const NO_OTHER: &str = "Refused: no other account has this message";

/// What the accounts of the window have read, the latest last, each by its
/// account's index.
#[derive(Default)]
pub(super) struct ReadByOthers(Vec<(usize, ReadThere)>);

impl ReadByOthers {
    fn keep(&mut self, account: usize, there: ReadThere) {
        self.0
            .retain(|(of, known)| *of != account || !there.says_more(known));
        if self.0.len() >= KEPT {
            self.0.remove(0);
        }
        self.0.push((account, there));
    }

    /// An account was removed: what it read says nothing any more.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.0.retain(|(of, _)| *of != account);
    }
}

impl Workspace {
    /// Account `account` has read this: the others of the window are told.
    pub(super) fn read_there(&mut self, account: usize, there: ReadThere) {
        for (other, wait) in self.waits_of_others(account) {
            self.read_elsewhere(other, there.clone(), wait);
        }
        self.read_by_others.keep(account, there);
    }

    /// Account `account` has a new actor: it is told what the others read
    /// before it came.
    pub(super) fn catch_up_with_others(&mut self, account: usize) {
        let known: Vec<ReadThere> = self
            .read_by_others
            .0
            .iter()
            .filter(|(of, _)| *of != account)
            .map(|(_, there)| there.clone())
            .collect();
        for there in known {
            if let Some(wait) = self.waits(&[account]).first().map(|(_, wait)| *wait) {
                self.read_elsewhere(account, there, wait);
            }
        }
    }

    fn read_elsewhere(&self, account: usize, there: ReadThere, wait: Duration) {
        if let Some(model) = self.accounts.get(account).filter(|model| !model.removed) {
            let read = ReadElsewhere { there, wait };
            // One without an actor is told once it has one.
            let _told = model.handle.command(Command::ReadElsewhere(read));
        }
    }

    fn waits_of_others(&self, account: usize) -> Vec<(usize, Duration)> {
        let mut others = self.live_accounts();
        others.retain(|other| *other != account);
        self.waits(&others)
    }

    /// How long each of `accounts` waits from now, one after another.
    fn waits(&self, accounts: &[usize]) -> Vec<(usize, Duration)> {
        let mut raws = Vec::new();
        let mut draws = Vec::new();
        for account in accounts {
            let raw = self.accounts.get(*account).map(|m| m.acct.as_u128());
            let seed = kyubi_matrix::storage::keys::random_seed();
            if let (Some(raw), Ok(seed)) = (raw, seed) {
                raws.push((raw, *account));
                draws.push(Draw {
                    account: AcctId::new(raw),
                    seed,
                });
            }
        }
        let bounds = GapBounds {
            min: FAN_OUT_MIN_GAP_MS,
            max: FAN_OUT_MAX_GAP_MS,
        };
        let mut after = Duration::ZERO;
        fan_out_schedule(&draws, bounds)
            .into_iter()
            .filter_map(|step| {
                after += Duration::from_millis(u64::from(step.wait));
                let of = raws.iter().find(|(raw, _)| *raw == step.account.raw())?;
                Some((of.1, after))
            })
            .collect()
    }

    /// The other accounts that have the message of number `event`, which is
    /// listed under `account`, each with its room.
    pub(super) fn also_in(&self, account: usize, event: u64) -> Vec<Place> {
        let mut others = self.live_accounts();
        others.retain(|other| *other != account);
        others
            .into_iter()
            .filter_map(|other| {
                let notes = self.accounts.get(other)?.heard.notes();
                let note = notes.iter().find(|note| note.event == event)?;
                Some((other, RoomKey(note.room)))
            })
            .collect()
    }

    /// The message of a row and the account it is listed under.
    fn message_on(line: Line) -> Option<(usize, u64)> {
        match line {
            Line::Note { at, event, .. } => Some((at.0, event)),
            Line::Room { at, opens, .. } => Some((at.0, opens?)),
            _ => None,
        }
    }

    /// The other accounts that the message of a row can be opened in.
    pub(super) fn others_of(&self, line: Line) -> Vec<Place> {
        Self::message_on(line)
            .map_or_else(Vec::new, |(account, event)| self.also_in(account, event))
    }

    /// `notifications::OpenAs`: opens the message of the selected row in the
    /// account of number `named`, or in the first other one that has it.
    pub(super) fn open_inbox_row_as(
        &mut self,
        named: Option<u64>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let line = match self.chosen_line() {
            Ok(line) => line,
            Err(refused) => {
                self.refuse_in_inbox(refused, cx);
                return;
            }
        };
        let named = named.map(|number| usize::try_from(number).unwrap_or(0).checked_sub(1));
        let others = self.others_of(line);
        let other = others
            .into_iter()
            .find(|(account, _)| named.is_none_or(|named| named == Some(*account)));
        let message = Self::message_on(line).and_then(|(_, number)| {
            let mut notes = self.inbox.notes().iter();
            let root = notes
                .find(|note| note.event == number)
                .and_then(|note| self.inbox.shared_event(note.thread?));
            Some((self.inbox.shared_event(number)?, root))
        });
        let (Some((account, room)), Some((event, root))) = (other, message) else {
            self.refuse_in_inbox(NO_OTHER, cx);
            return;
        };
        self.status = None;
        self.preview_room(account, room, true, window, cx);
        self.end_landing(cx);
        if self.status.is_none() {
            let target = landing::Target {
                account,
                room,
                event,
                root,
                deleted: false,
            };
            self.land_on(target, Way::Go, window, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The accounts that have a message beside the one it is listed under: what
    /// says so to a screen reader, and their faces.
    pub(super) fn also_in_faces(
        &self,
        panel: u64,
        account: usize,
        event: u64,
    ) -> Option<(String, AnyElement)> {
        let others = self.also_in(account, event);
        let names: Vec<&str> = others
            .iter()
            .filter_map(|(other, _)| self.accounts.get(*other))
            .map(|model| model.label.as_str())
            .collect();
        if names.is_empty() {
            return None;
        }
        let said = format!("also in {}", names.join(", "));
        let id = format!("inbox-{panel}-also-{event}");
        let faces = others
            .iter()
            .map(|(other, _)| self.account_face(*other, 14.));
        let drawn = div()
            .id(gpui::SharedString::from(id.clone()))
            .debug_selector(|| id)
            .flex_none()
            .flex()
            .flex_row()
            .gap(scaled(2.))
            .tooltip(super::navigator_view::tip(format!(
                "Also in {}",
                names.join(", ")
            )))
            .children(faces)
            .into_any_element();
        Some((said, drawn))
    }

    /// Whether the room of a row can be marked read for its account only: where
    /// another account has something of it.
    pub(super) fn reads_alone(&self, line: Line) -> bool {
        matches!(line, Line::Room { .. } | Line::Note { .. }) && !self.others_of(line).is_empty()
    }

    /// Takes away the desktop's notifications of messages that have been read
    /// since.
    pub(super) fn dismiss_read(&mut self, cx: &mut App) {
        let done = |event| {
            let number = self.inbox.known_number(event);
            number.is_some_and(|number| {
                let mut notes = self.inbox.notes().iter();
                notes.any(|note| note.event == number && note.done)
            })
        };
        let read = self.notifier.of_messages(done);
        self.notifier.dismiss(&read, cx);
    }
}
