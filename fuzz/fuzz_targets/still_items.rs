// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a HEIC or AVIF file says of its pictures, as the confined process
//! reads it before FFmpeg does (D856; docs/testing-and-automation.md, 8.
//! Fuzzing). The input is the file.
//!
//! The target asserts no panic, and that the file FFmpeg gets says the same
//! when it is read again, byte for byte.

#![no_main]

use kyubi_player::items::rewritten;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|file: &[u8]| {
    if let Some((meant, new)) = rewritten(file) {
        assert_eq!(rewritten(&new), Some((meant, new)));
    }
});
