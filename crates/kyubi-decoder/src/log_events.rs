// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The log events `kyubi-decoder`'s client emits, declared once
//! ([testing-and-automation.md](../../docs/testing-and-automation.md#7-log-event-names)):
//! each name is a written-out constant passed through tracing's `name:`
//! argument, and [`EVENTS`] lists every one with its level and its fields'
//! names and JSON types. `tests/it/log_events.rs` pins the list. No field
//! says anything about a file but how its question ended. The decoding
//! process itself logs nothing.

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

/// A decoding process started and may be handed files.
pub const DECODER_STARTED: &str = "decoder.started";
/// One did not start, or may be handed nothing.
pub const DECODER_START_FAILED: &str = "decoder.start_failed";
/// One was ended, or ended by itself, while kyubi still wanted it.
pub const DECODER_ENDED: &str = "decoder.ended";

/// Every event the client emits.
pub const EVENTS: &[EventDecl] = &[
    EventDecl {
        name: DECODER_STARTED,
        level: "info",
        fields: &[("took_ms", "number")],
    },
    EventDecl {
        name: DECODER_START_FAILED,
        level: "error",
        fields: &[("failures", "number"), ("reason", "string")],
    },
    EventDecl {
        name: DECODER_ENDED,
        level: "warn",
        fields: &[("in_hand", "number"), ("reason", "string")],
    },
];
