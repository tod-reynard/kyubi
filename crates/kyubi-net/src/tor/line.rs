// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The helper's stdout lines (protocol version 1), and the event each one
//! feeds to [`restart_step`](kyubi_core::network::restart_step).
//!
//! Parsing a line is EX-5: serde does it. Turning a parsed line into a
//! [`HelperEvent`] carries it over field for field and decides nothing. The
//! fuzz workspace includes this file by path (`fuzz/fuzz_targets/helper_stdout.rs`),
//! so it uses only `serde`, `serde_json` and `kyubi-core`, and the target
//! runs the supervisor's own parse and mapping without this crate's network
//! graph.

use std::net::IpAddr;

use kyubi_core::network::HelperEvent;
use serde::Deserialize;

/// One hop of a circuit, as the helper tells it
/// ([D1351](../../../../docs/architecture.md#decision-records)).
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Hop {
    /// A relay.
    Relay {
        /// Every IP address it is known by.
        addresses: Vec<IpAddr>,
    },
    /// The first relay where the user has bridges. The helper keeps its
    /// address.
    Bridge,
    /// Everything an onion service chose.
    Onion,
}

// Which relays an account uses goes to the window to be drawn, and into no
// log, error or other text.
impl std::fmt::Debug for Hop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Relay { .. } => "Relay",
            Self::Bridge => "Bridge",
            Self::Onion => "Onion",
        })
    }
}

/// A line the helper wrote to stdout (protocol version 1).
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum HelperLine {
    /// `listening {port, protocol}`.
    Listening {
        /// The SOCKS port.
        port: u16,
        /// The protocol version.
        protocol: u32,
    },
    /// `bootstrap {frac, ready, blocked, text}`.
    Bootstrap {
        /// Progress from 0 to 1.
        frac: f32,
        /// Ready for traffic.
        ready: bool,
        /// Arti's blockage text, if any.
        blocked: Option<String>,
        /// The status text.
        #[expect(dead_code, reason = "shown by the status bar once it exists")]
        text: String,
    },
    /// `circuits {ask, circuits}`.
    Circuits {
        /// The number of the question it answers.
        ask: u64,
        /// The circuits in use, that of the newest stream first.
        circuits: Vec<Vec<Hop>>,
    },
    /// `error {kind, text}`.
    Error {
        /// The error's kind.
        kind: String,
        /// Its text.
        #[expect(dead_code, reason = "shown by the status bar once it exists")]
        text: String,
    },
}

/// Parses one line of the helper's stdout, without its line ending.
pub(crate) fn parse(line: &str) -> Result<HelperLine, serde_json::Error> {
    serde_json::from_str(line)
}

impl HelperLine {
    /// The event this line feeds to the core, as of `at_secs`: `listening`
    /// and `bootstrap` carried over, `circuits` none (it answers a question of the
    /// window's) and `error` none (the supervisor only logs it). A `listening` line of another protocol version is fed all the
    /// same; the supervisor logs the mismatch.
    pub(crate) fn event(&self, at_secs: u64) -> Option<HelperEvent> {
        match *self {
            Self::Listening { port, .. } => Some(HelperEvent::Listening { port }),
            Self::Bootstrap { ready, .. } => Some(HelperEvent::Bootstrap { ready, at_secs }),
            Self::Circuits { .. } | Self::Error { .. } => None,
        }
    }
}

/// A bootstrap fraction as a whole percentage, clamped to 0..=100.
pub(crate) fn percent(frac: f32) -> u8 {
    let scaled = (frac.clamp(0.0, 1.0) * 100.0).round();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0..=100 first"
    )]
    let p = scaled as u8;
    p
}
