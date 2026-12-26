// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Drawing a received SVG (D930, D931; docs/testing-and-automation.md, 8.
//! Fuzzing), as the decoding process does it: arbitrary bytes as the file.
//!
//! resvg is known to panic, and to run without end, on files made for that,
//! which is why it has a process to itself and two seconds. So the target
//! lets panics pass, and `scripts/fuzz.sh` lets a run that takes too long, too
//! much memory or a second panic pass. What is looked for is what the process
//! is no answer to: an error in memory, which the sanitizer reports, and a
//! drawing of another size than the one asked for, which kyubi would refuse.

#![no_main]

use std::panic::{catch_unwind, set_hook};

use kyubi_decoder::Palette;
use libfuzzer_sys::fuzz_target;

/// A dark theme, so that both halves of what a file says are met: this one's
/// for the names, and paper's for the rest.
const PALETTE: Palette = Palette {
    dark: true,
    ..Palette::PAPER
};

/// Small, so that many files are drawn.
const SIDE: u32 = 100;

fuzz_target!(
    // In place of the hook that ends the run at a panic.
    init: set_hook(Box::new(|_| {})),
    |data: &[u8]| {
        let Ok(Some(drawn)) = catch_unwind(|| kyubi_decoder::draw(SIDE, &PALETTE, data)) else {
            return;
        };
        let (width, height) = drawn.image.dimensions();
        if width.max(height) != SIDE || width.min(height) == 0 {
            // libFuzzer passes on a line of a child only if it says so.
            eprintln!("ERROR: WRONG SIZE, {width} by {height}");
            std::process::abort();
        }
    }
);
