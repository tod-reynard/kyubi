// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The settings store as the UI holds it: one per process, loaded by
//! `kyubi` at startup with the command line's `--set` values in it
//! ([configuration.md](../../docs/configuration.md#as-built-in-kyubi-settings)).
//! Views read a context's values through it and write through
//! `Settings::write`; nothing else keeps a copy of a setting.

use std::collections::HashMap;
use std::rc::Rc;

use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::rooms::RoomReport;
use kyubi_settings::store::Settings;

/// The process's settings store, as a GPUI global.
pub struct SettingsGlobal(pub Settings);

impl gpui::Global for SettingsGlobal {}

/// What the settings editors of rooms and spaces show, by account and room.
/// The store needs the room's ID and its spaces to say it, which only the
/// account's actor knows, so an editor asks the actor
/// (`Command::ReportRoomSettings`) and `kyubi` puts the store's answer here,
/// which names no room (D146).
#[derive(Default)]
pub struct RoomReports(HashMap<(String, RoomKey), Rc<RoomReport>>);

impl gpui::Global for RoomReports {}

impl RoomReports {
    /// Takes the report of a room of the account `acct`.
    pub fn put(&mut self, acct: &str, room: RoomKey, report: RoomReport) {
        self.0.insert((acct.to_owned(), room), Rc::new(report));
    }

    /// The last report of a room of the account `acct`.
    pub fn get(&self, acct: &str, room: RoomKey) -> Option<Rc<RoomReport>> {
        self.0.get(&(acct.to_owned(), room)).cloned()
    }

    /// Keeps the reports of the rooms that `shown` says an editor shows.
    pub fn keep(&mut self, shown: impl Fn(&str, RoomKey) -> bool) {
        self.0.retain(|(acct, room), _| shown(acct, *room));
    }
}
