// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The helper's stdin and stdout protocol, version 1: newline-delimited JSON
//! ([privacy-and-security.md, Messages](../../docs/privacy-and-security.md#the-kyubi-tor-helper)).
//!
//! Parsing and serializing a wire format is EX-5: serde does it, and nothing
//! here decides anything. The example lines in `tests/protocol-v1.jsonl` are
//! read by this crate's tests and by `kyubi-net`'s, so the two workspaces
//! agree on the format without sharing a crate (D5).

use std::collections::BTreeMap;
use std::net::IpAddr;

use serde::{Deserialize, Serialize};

/// The protocol version the `listening` event reports.
pub(crate) const PROTOCOL: u32 = 1;

/// What kind of client a slot is: the one-to-one carrier of
/// `kyubi_socks::creds::SlotKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    /// An account's own slot.
    Account,
    /// The slot of one onboarding attempt.
    Throwaway,
    /// An isolated slot, pinned to the host of its first request.
    PerDestination,
}

/// A message from the supervisor.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Incoming {
    /// Bridges and pluggable transports. Sent before the first `add_client`.
    Configure {
        /// Bridge lines, as the user entered them.
        #[serde(default)]
        bridges: Vec<String>,
        /// Transport name to the executable that provides it.
        #[serde(default)]
        transports: BTreeMap<String, String>,
    },
    /// Register one slot's credentials.
    AddClient {
        /// The slot's random ID.
        slot: u64,
        /// The SOCKS username.
        user: String,
        /// The SOCKS password.
        pass: String,
        /// What kind of client the slot is.
        kind: Kind,
    },
    /// Drop one slot and close its streams.
    RemoveClient {
        /// The slot's ID.
        slot: u64,
    },
    /// Tell which circuits one slot's open streams use (D1351).
    Circuits {
        /// The supervisor's number of the question, which the answer has.
        ask: u64,
        /// The slot's ID.
        slot: u64,
    },
    /// Suspend or resume arti's background tasks.
    Dormant {
        /// `soft` or `normal`.
        mode: DormantMode,
    },
    /// Exit cleanly.
    Shutdown,
}

/// `dormant`'s mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DormantMode {
    /// `DormantMode::Soft`.
    Soft,
    /// `DormantMode::Normal`.
    Normal,
}

/// One hop of a circuit, as the supervisor is told of it.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Hop {
    /// A relay, with every IP address it is known by.
    Relay {
        /// The addresses, without ports.
        addresses: Vec<IpAddr>,
    },
    /// The first relay where the user has bridges. Its address is a secret
    /// and is not told (D1350).
    Bridge,
    /// Everything an onion service chose, which nobody here can see.
    Onion,
}

// Which relays an account uses goes to the window alone, never to a log.
impl std::fmt::Debug for Hop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Relay { .. } => "Relay",
            Self::Bridge => "Bridge",
            Self::Onion => "Onion",
        })
    }
}

/// A message to the supervisor.
#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum Outgoing {
    /// The SOCKS port is bound.
    Listening {
        /// The port on `127.0.0.1`.
        port: u16,
        /// [`PROTOCOL`].
        protocol: u32,
    },
    /// Bootstrap progress.
    Bootstrap {
        /// `BootstrapStatus::as_frac()`.
        frac: f32,
        /// `BootstrapStatus::ready_for_traffic()`.
        ready: bool,
        /// `BootstrapStatus::blocked()`, as its text.
        blocked: Option<String>,
        /// The status's text.
        text: String,
    },
    /// The answer to [`Incoming::Circuits`].
    Circuits {
        /// The question's number.
        ask: u64,
        /// Each circuit in use once, that of the newest stream first, as its
        /// hops in order.
        circuits: Vec<Vec<Hop>>,
    },
    /// A recoverable error. `text` names no host, credential or slot.
    Error {
        /// A fixed name for the error's kind.
        kind: &'static str,
        /// A fixed or library description.
        text: String,
    },
}

/// Parses one line from stdin.
pub(crate) fn parse(line: &str) -> Result<Incoming, serde_json::Error> {
    serde_json::from_str(line)
}

/// One line for stdout, without its newline.
pub(crate) fn line(message: &Outgoing) -> String {
    // A struct of strings, numbers and booleans always serializes; the
    // fallback is never reached and names no value.
    serde_json::to_string(message).unwrap_or_else(|_never| {
        r#"{"type":"error","kind":"internal","text":"serialize"}"#.to_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLES: &str = include_str!("../tests/protocol-v1.jsonl");

    /// Every example line of the shared fixture parses, or serializes back
    /// to itself, by its direction.
    #[test]
    fn the_shared_examples_parse() {
        let mut incoming = 0;
        let mut outgoing = 0;
        for raw in EXAMPLES.lines().filter(|l| !l.trim().is_empty()) {
            let (dir, json) = raw.split_once(' ').expect("a direction and a line");
            match dir {
                "in" => {
                    parse(json).unwrap_or_else(|e| panic!("{json}: {e}"));
                    incoming += 1;
                }
                "out" => {
                    let value: serde_json::Value = serde_json::from_str(json).expect("json");
                    assert!(value.get("type").is_some());
                    outgoing += 1;
                }
                other => panic!("unknown direction {other}"),
            }
        }
        assert!(incoming >= 7 && outgoing >= 4);
    }

    #[test]
    fn the_events_serialize_as_documented() {
        assert_eq!(
            line(&Outgoing::Listening {
                port: 9050,
                protocol: PROTOCOL
            }),
            r#"{"type":"listening","port":9050,"protocol":1}"#
        );
        assert_eq!(
            line(&Outgoing::Bootstrap {
                frac: 1.0,
                ready: true,
                blocked: None,
                text: "done".to_owned()
            }),
            r#"{"type":"bootstrap","frac":1.0,"ready":true,"blocked":null,"text":"done"}"#
        );
    }

    #[test]
    fn circuits_serialize_as_documented_and_are_in_no_debug_text() {
        let answer = Outgoing::Circuits {
            ask: 7,
            circuits: vec![
                vec![
                    Hop::Bridge,
                    Hop::Relay {
                        addresses: vec![[192, 0, 2, 7].into()],
                    },
                ],
                vec![
                    Hop::Relay {
                        addresses: Vec::new(),
                    },
                    Hop::Onion,
                ],
            ],
        };
        assert_eq!(
            line(&answer),
            concat!(
                r#"{"type":"circuits","ask":7,"circuits":[[{"kind":"bridge"},"#,
                r#"{"kind":"relay","addresses":["192.0.2.7"]}],"#,
                r#"[{"kind":"relay","addresses":[]},{"kind":"onion"}]]}"#
            )
        );
        assert!(!format!("{answer:?}").contains("192.0.2"));
    }

    #[test]
    fn unknown_fields_and_the_old_flag_are_refused() {
        for line in [
            r#"{"type":"add_client","slot":1,"user":"u","pass":"p","per_destination":false}"#,
            r#"{"type":"remove_client","slot":1,"extra":1}"#,
            r#"{"type":"launch_missiles"}"#,
        ] {
            parse(line).expect_err(line);
        }
    }
}
