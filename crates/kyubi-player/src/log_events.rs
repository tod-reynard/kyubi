// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The log events `kyubi-player`'s client emits, declared once
//! ([testing-and-automation.md](../../docs/testing-and-automation.md#7-log-event-names)):
//! each name is a written-out constant passed through tracing's `name:`
//! argument, and [`EVENTS`] lists every one with its level and its fields'
//! names and JSON types. `tests/it/log_events.rs` pins the list. No field
//! says anything about a file but how its process ended. The process itself
//! logs nothing.

pub use kyubi_decoder::log_events::EventDecl;

/// A process started and may be handed a file.
pub const PLAYER_STARTED: &str = "player.started";
/// One did not start, or may be handed nothing.
pub const PLAYER_START_FAILED: &str = "player.start_failed";
/// One ended, or was ended, while its file played.
pub const PLAYER_ENDED: &str = "player.ended";

/// Every event the client emits.
pub const EVENTS: &[EventDecl] = &[
    EventDecl {
        name: PLAYER_STARTED,
        level: "debug",
        fields: &[("took_ms", "number")],
    },
    EventDecl {
        name: PLAYER_START_FAILED,
        level: "error",
        fields: &[("failures", "number"), ("reason", "string")],
    },
    EventDecl {
        name: PLAYER_ENDED,
        level: "warn",
        fields: &[("reason", "string")],
    },
];
