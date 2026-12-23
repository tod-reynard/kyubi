// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The log events `kyubi-net` emits, declared once
//! ([testing-and-automation.md](../../docs/testing-and-automation.md#7-log-event-names)):
//! each name is a written-out constant passed through tracing's `name:`
//! argument, and [`EVENTS`] lists every one with its level and its fields'
//! names and JSON types. `tests/log_events.rs` pins the list. No name and no
//! field carries a host, a credential or a slot ID.

/// One declared event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventDecl {
    /// The event's name, lowercase and dotted.
    pub name: &'static str,
    /// Its level, by the table in `kyubi-matrix`'s `log_events` (D770). An
    /// event with two has the usual one first and a `|` between them.
    pub level: &'static str,
    /// Its fields' names and JSON types.
    pub fields: &'static [(&'static str, &'static str)],
}

/// The supervisor started a helper instance.
pub const TOR_HELPER_SPAWNED: &str = "net.tor_helper_spawned";
/// The helper binary could not be started.
pub const TOR_HELPER_SPAWN_FAILED: &str = "net.tor_helper_spawn_failed";
/// A helper instance exited, or its stdout ended.
pub const TOR_HELPER_EXITED: &str = "net.tor_helper_exited";
/// The helper reported its SOCKS port.
pub const TOR_HELPER_LISTENING: &str = "net.tor_helper_listening";
/// The helper reported bootstrap progress: `info` once it is ready, `debug`
/// on the way there.
pub const TOR_BOOTSTRAP: &str = "net.tor_bootstrap";
/// Tor cannot connect at all, as arti sees it: its bootstrap stopped at
/// `percent`. Said once until it goes on. Arti's own words for it stay out,
/// since they can name an address.
pub const TOR_BLOCKED: &str = "net.tor_blocked";
/// The helper reported a recoverable error.
pub const TOR_HELPER_ERROR: &str = "net.tor_helper_error";
/// A line the helper wrote to stderr, passed on for the redactor.
pub const TOR_HELPER_LOG: &str = "net.tor_helper_log";
/// The Tor accounts' connect gates closed or opened.
pub const TOR_GATES: &str = "net.tor_gates";
/// The supervisor stopped restarting the helper.
pub const TOR_GAVE_UP: &str = "net.tor_gave_up";
/// One account's gate stays closed until the next opening, because its
/// delay could not be drawn.
pub const TOR_GATE_KEPT_CLOSED: &str = "net.tor_gate_kept_closed";

/// Every event `kyubi-net` emits.
pub const EVENTS: &[EventDecl] = &[
    EventDecl {
        name: TOR_HELPER_SPAWNED,
        level: "info",
        fields: &[("port_hint", "number")],
    },
    EventDecl {
        name: TOR_HELPER_SPAWN_FAILED,
        level: "warn",
        fields: &[("reason", "string")],
    },
    EventDecl {
        name: TOR_HELPER_EXITED,
        level: "warn",
        fields: &[("code", "number"), ("has_code", "boolean")],
    },
    EventDecl {
        name: TOR_HELPER_LISTENING,
        level: "debug",
        fields: &[("new_port", "boolean")],
    },
    EventDecl {
        name: TOR_BOOTSTRAP,
        level: "debug|info",
        fields: &[("percent", "number"), ("ready", "boolean")],
    },
    EventDecl {
        name: TOR_BLOCKED,
        level: "warn",
        fields: &[("percent", "number")],
    },
    EventDecl {
        name: TOR_HELPER_ERROR,
        level: "warn",
        fields: &[("kind", "string")],
    },
    EventDecl {
        name: TOR_HELPER_LOG,
        level: "debug",
        fields: &[("line", "string")],
    },
    EventDecl {
        name: TOR_GATES,
        level: "info",
        fields: &[("open", "boolean")],
    },
    EventDecl {
        name: TOR_GAVE_UP,
        level: "error",
        fields: &[("maybe_outdated", "boolean")],
    },
    EventDecl {
        name: TOR_GATE_KEPT_CLOSED,
        level: "warn",
        fields: &[("reason", "string")],
    },
];
