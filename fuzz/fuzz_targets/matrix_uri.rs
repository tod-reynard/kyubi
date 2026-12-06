// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Matrix URI parsers (`kyubi_core::ids::MatrixUri`), which read every
//! link a received message carries. They are verified (ID-3: no panic on
//! any input); fuzzing checks the exec code and the trusted base the proof
//! rests on, as a received message's bytes reach it.

#![no_main]

use kyubi_core::ids::MatrixUri;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let _parsed = MatrixUri::parse(text);
    let _matrix_to = MatrixUri::parse_matrix_to(text);
    let _link = MatrixUri::parse_link(text);
});
