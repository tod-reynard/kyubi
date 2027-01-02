// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `kyubi-tor` helper's stdout as `kyubi-net`'s supervisor reads it
//! (docs/testing-and-automation.md, 8. Fuzzing): lines split as tokio's
//! `Lines` splits them, each parsed by the supervisor's own reader
//! (`kyubi-net/src/tor/line.rs`, included by path so that reqwest and tokio
//! stay out of the build) and turned into the event it feeds to the verified
//! `restart_step`, and the end of the input fed as the instance's exit.
//!
//! The target asserts what a confused supervisor would get wrong: the Tor
//! accounts' gates are open only after a `listening` line followed by a
//! ready `bootstrap` line, and only on the port that `listening` line named;
//! an exit closes them; and a bootstrap fraction shows as a percentage of at
//! most 100.

#![no_main]

use kyubi_core::network::{HelperEvent, SupervisorState, restart_step};
use libfuzzer_sys::fuzz_target;

#[path = "../../crates/kyubi-net/src/tor/line.rs"]
mod line;

use line::{HelperLine, percent};

fuzz_target!(|data: &[u8]| {
    let mut core = SupervisorState::started();
    let mut last_port: Option<u16> = None;
    let mut ready_since_listening = false;
    let mut at_secs = 0u64;
    let mut rest = data;
    while !rest.is_empty() {
        // tokio's `Lines`: up to a `\n`, without it and a `\r` before it; a
        // last line without `\n` counts; bytes that are not UTF-8 end the
        // reading as an error does.
        let (raw, next) = match rest.iter().position(|b| *b == b'\n') {
            Some(at) => (&rest[..at], &rest[at + 1..]),
            None => (rest, &rest[rest.len()..]),
        };
        rest = next;
        let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
        let Ok(text) = std::str::from_utf8(raw) else {
            break;
        };
        at_secs += 1;
        let Ok(parsed) = line::parse(text) else {
            continue;
        };
        match &parsed {
            HelperLine::Listening { port, protocol } => {
                let _ = protocol;
                last_port = Some(*port);
                ready_since_listening = false;
            }
            HelperLine::Bootstrap {
                frac,
                ready,
                blocked,
                ..
            } => {
                assert!(percent(*frac) <= 100, "a percentage above 100");
                let _ = blocked.is_some();
                ready_since_listening |= *ready && last_port.is_some();
            }
            HelperLine::Circuits { ask, circuits } => {
                let _ = (ask, circuits.len());
            }
            HelperLine::Error { kind, .. } => {
                let _ = kind.len();
            }
        }
        if let Some(ev) = parsed.event(at_secs) {
            let (next, _commands) = restart_step(&core, ev);
            core = next;
        }
        if core.gates_open() {
            assert!(
                ready_since_listening,
                "gates open without a ready bootstrap after listening"
            );
            assert_eq!(
                core.port(),
                last_port,
                "gates open on a port the helper did not name last"
            );
        }
    }
    let (core, _commands) = restart_step(
        &core,
        HelperEvent::Exited {
            code: None,
            at_secs: at_secs + 1,
        },
    );
    assert!(!core.gates_open(), "gates open after the helper exited");
});
