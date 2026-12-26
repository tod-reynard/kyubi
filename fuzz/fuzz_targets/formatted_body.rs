// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A received message's `formatted_body`: kyubi-matrix's HTML parser (html5ever
//! into a flat token list, EX-3) and then the verified sanitizer
//! (`kyubi_core::rich_text::sanitize`, HS-1 to HS-8), as the timeline runs
//! them (docs/testing-and-automation.md, 8. Fuzzing). The parser's source is
//! included from kyubi-ui rather than depended on, because kyubi-ui pulls in
//! GPUI, which has no place in a nightly sanitizer build. The target asserts
//! no panic, a `Close` for every `Open` from the parser, and the sanitizer's
//! limits on its output (HS-5).

#![no_main]

use std::time::{Duration, Instant};

use kyubi_core::rich_text::{HtmlToken, Limits, Rgb, RichToken, Theme, sanitize};
use libfuzzer_sys::fuzz_target;

#[path = "../../crates/kyubi-matrix/src/html.rs"]
mod html;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let tokens = html::tokens(text);
    // Read in pieces and within bounds, as a Markdown file is (D571), it is
    // the same.
    let until = Instant::now() + Duration::from_secs(60);
    let pieces = html::tokens_within(text, usize::MAX, until).expect("within the bounds");
    assert!(
        format!("{pieces:?}") == format!("{tokens:?}"),
        "a piece's end changes what is read"
    );
    let mut depth = 0usize;
    for token in &tokens {
        match token {
            HtmlToken::Open { .. } => depth += 1,
            HtmlToken::Close => {
                assert!(depth > 0, "a Close without its Open");
                depth -= 1;
            }
            HtmlToken::Text(_) => {}
        }
    }
    assert_eq!(depth, 0, "an Open without its Close");
    for high_contrast in [false, true] {
        let theme = Theme {
            background: Rgb {
                red: 255,
                green: 255,
                blue: 255,
            },
            high_contrast,
        };
        let limits = Limits::standard();
        let rich = sanitize(&tokens, limits, theme);
        let out = rich.tokens();
        assert!(
            out.len() <= 2 * tokens.len(),
            "more than two tokens per input token"
        );
        let spans = out
            .iter()
            .filter(|t| matches!(t, RichToken::Open { .. }))
            .count();
        assert!(spans <= limits.max_spans, "more spans than the limit");
    }
});
