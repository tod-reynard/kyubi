// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The log events `kyubi-matrix` emits, declared once
//! ([testing-and-automation.md](../../docs/testing-and-automation.md#7-log-event-names)):
//! each name is a written-out constant passed through tracing's `name:`
//! argument, and [`EVENTS`] lists every one with its level and the names
//! and JSON types of its fields. A test pins the list. No name and no field
//! carries data, which is what makes the `kyubi logs` outline safe to read.

/// One declared event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventDecl {
    /// The event's name, lowercase and dotted.
    pub name: &'static str,
    /// Its level.
    pub level: &'static str,
    /// Its fields' names and JSON types.
    pub fields: &'static [(&'static str, &'static str)],
}

/// The span every task of an account actor runs in; its one field is
/// `acct`, the `acct-id`, never the MXID.
pub const ACCOUNT_SPAN: &str = "account";

/// The actor started: sync and the room list are built. `presence_offline`
/// says whether presence was set offline before the first sync.
pub const ACCOUNT_STARTED: &str = "account.started";
/// The account's state changed.
pub const ACCOUNT_STATE_CHANGED: &str = "account.state_changed";
/// A refreshed session was written.
pub const ACCOUNT_SESSION_PERSISTED: &str = "account.session_persisted";
/// A room's timeline was opened.
pub const ACCOUNT_TIMELINE_OPENED: &str = "account.timeline_opened";
/// A message could not be queued.
pub const ACCOUNT_SEND_FAILED: &str = "account.send_failed";

/// Every event `kyubi-matrix` emits.
pub const EVENTS: &[EventDecl] = &[
    EventDecl {
        name: ACCOUNT_STARTED,
        level: "info",
        fields: &[("presence_offline", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_STATE_CHANGED,
        level: "info",
        fields: &[("state", "string")],
    },
    EventDecl {
        name: ACCOUNT_SESSION_PERSISTED,
        level: "info",
        fields: &[("ok", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_TIMELINE_OPENED,
        level: "info",
        fields: &[("rows", "number")],
    },
    EventDecl {
        name: ACCOUNT_SEND_FAILED,
        level: "warn",
        fields: &[("reason", "string")],
    },
];
