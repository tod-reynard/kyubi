// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! When the messages came in (D709;
//! [architecture.md](../../../../docs/architecture.md#decision-records)).
//!
//! An account's actor tells the time of each message that a row shows, once
//! it knows one (`kyubi_matrix::account::arrivals`). The tooltip of the
//! message's time says it under the time of sending where the two differ
//! (TI-22), and it decides whether the message is marked as late (TI-23).
//!
//! It says when this computer was on. So it goes into no snapshot, no log and
//! no `Debug` output: [`Arrived`] has none.

use std::collections::HashMap;

use gpui::prelude::*;
use gpui::{Div, SharedString, Stateful};
use kyubi_core::message_arrivals::{Came, reached, says_received};
use kyubi_matrix::account::rows::{RowKey, TimelineRow};

use super::Workspace;
use super::navigator_view::tip;
use super::whole_time::{SENT, said};

/// What a time of arrival is the time of.
pub(super) const RECEIVED: &str = "Received";

/// When the messages that rows show came in, by account and row.
#[derive(Default)]
pub(super) struct Arrived(HashMap<(usize, RowKey), Came>);

impl Arrived {
    /// `account` tells when the messages of `rows` came.
    pub(super) fn told(&mut self, account: usize, rows: Vec<(RowKey, Came)>) {
        let rows = rows.into_iter();
        self.0
            .extend(rows.map(|(row, came)| ((account, row), came)));
    }

    /// Forgets the messages of an account whose slot is emptied.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.0.retain(|(of, _), _| *of != account);
    }

    /// The time that decides whether the message of `row` is late, where one
    /// does (TI-23).
    pub(super) fn reached(&self, account: usize, row: RowKey) -> Option<u64> {
        reached(self.0.get(&(account, row)).copied())
    }

    /// "Received …", whole, where the message of `row` came in at another
    /// time than it was sent (TI-22).
    pub(super) fn received(&self, account: usize, row: &TimelineRow) -> Option<String> {
        let came = self.0.get(&(account, row.key))?;
        says_received(row.time, came.at)
            .then(|| said(RECEIVED, came.at))
            .flatten()
    }
}

impl Workspace {
    /// `d`, which draws the time of `account`'s message `row` short, with
    /// the tooltip that says when it was sent and, on a line of its own,
    /// when it came in. `id` is its own in the window.
    pub(super) fn message_time(
        &self,
        d: Div,
        id: impl Into<SharedString>,
        account: usize,
        row: &TimelineRow,
    ) -> Stateful<Div> {
        let sent = row.time.and_then(|at| said(SENT, at));
        let lines = [sent, self.arrived.received(account, row)];
        let lines: Vec<String> = lines.into_iter().flatten().collect();
        d.id(id.into())
            .when(!lines.is_empty(), |d| d.tooltip(tip(lines.join("\n"))))
    }
}
