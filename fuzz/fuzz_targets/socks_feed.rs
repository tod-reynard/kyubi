// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi_socks::handshake::Handshake::feed`, the SOCKS5 parser the Tor
//! helper runs on every connection to its local port. It is verified (SX-1
//! to SX-8); fuzzing checks the exec code, the trusted base the proof rests
//! on, and the boundary (docs/verification.md, Property tests in the
//! shell). The input is driven the way the helper's bridge drives it: read
//! exactly `need()` bytes and feed them, until the handshake connects,
//! closes or the input runs out. SX-8 bounds a handshake to ten feeds and
//! 1,032 bytes; the target asserts both, and that no handshake connects
//! without the registered credentials.

#![no_main]

use kyubi_socks::creds::{Credential, CredentialMap, Slot, SlotKind};
use kyubi_socks::handshake::{Handshake, Step};
use libfuzzer_sys::fuzz_target;

/// The registered credentials. The corpus's recorded handshakes carry them.
const USER: &[u8] = b"0123456789abcdef0123456789abcdef";
const PASS: &[u8] = b"fedcba9876543210fedcba9876543210";

fuzz_target!(|data: &[u8]| {
    let credential = Credential {
        username: USER.to_vec(),
        password: PASS.to_vec(),
        slot: Slot {
            id: 0x5eed,
            kind: SlotKind::Account,
        },
    };
    let Ok(mut map) = CredentialMap::new(&[credential]) else {
        panic!("one well-formed credential makes a map");
    };
    let mut handshake = Handshake::new();
    let mut read = 0usize;
    let mut feeds = 0usize;
    loop {
        let need = usize::from(handshake.need());
        let Some(chunk) = data.get(read..read + need) else {
            return;
        };
        read += need;
        feeds += 1;
        assert!(feeds <= 10, "a handshake ends within ten feeds (SX-8)");
        assert!(read <= 1032, "a handshake reads at most 1,032 bytes");
        match handshake.feed(chunk, &mut map) {
            Step::Need(_) | Step::Reply(_) => {}
            Step::Close(_) => return,
            Step::Connect(_) => {
                // Only a handshake that carried the registered username
                // and password reaches a connection (SX-4, SX-5).
                let user = data.windows(USER.len()).any(|w| w == USER);
                let pass = data.windows(PASS.len()).any(|w| w == PASS);
                assert!(user && pass, "a connection without the credentials");
                return;
            }
        }
    }
});
