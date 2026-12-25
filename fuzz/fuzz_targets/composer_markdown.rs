// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A draft in the composer: kyubi-matrix's reader of its Markdown (comrak,
//! EX-3, and the verified sanitizer), as a send and the composer's colours
//! run it on whatever was typed or pasted
//! (docs/testing-and-automation.md, 8. Fuzzing). The reader's source is
//! included from kyubi-matrix rather than depended on, because kyubi-matrix
//! pulls in matrix-sdk. The target asserts no panic, that a draft without
//! formatting goes out as typed, that a formatted one is within the size
//! limit and says so in `body` when it hides something, and that every
//! coloured stretch is whole characters of the draft. Then the same draft
//! with its words behind `@` and `#` as mentions, with and without Markdown,
//! and hidden whole, as `/spoiler` sends it.

#![no_main]

use std::time::{Duration, Instant};

use libfuzzer_sys::fuzz_target;

#[expect(
    dead_code,
    reason = "a Markdown file's bounds are fuzzed with received messages"
)]
#[path = "../../crates/kyubi-matrix/src/html.rs"]
mod html;
#[path = "../../crates/kyubi-matrix/src/markdown.rs"]
mod markdown;

use markdown::{Named, Outgoing};

/// Whom every mention of a person names.
const CAROL: &str = "https://matrix.to/#/@carol:example.org";

fuzz_target!(|data: &[u8]| {
    let Ok(draft) = std::str::from_utf8(data) else {
        return;
    };
    if let Ok(message) = markdown::render(draft) {
        check(draft, &message);
    }
    for (range, _) in markdown::marks(draft) {
        assert!(draft.get(range).is_some_and(|text| !text.is_empty()));
    }

    let named = named(draft);
    if let Ok(message) = markdown::render_with(draft, &named) {
        check(draft, &message);
    }
    let typed = markdown::typed_with(draft, &named);
    assert_eq!(typed.body, draft, "as it was typed");
    check(draft, &typed);
    for (range, _) in markdown::marks_with(draft, &named) {
        assert!(draft.get(range).is_some_and(|text| !text.is_empty()));
    }

    // Hidden whole, with its first word as the reason: what plain clients
    // show is what they would of any other text.
    let reason = draft.split_whitespace().next().unwrap_or_default();
    if let Ok(message) = markdown::hidden_with(draft, &named, reason) {
        let html = message.html.expect("a spoiler is formatted");
        assert!(html.contains("<span data-mx-spoiler"), "nothing is hidden");
        assert!(html.len() + message.body.len() <= markdown::MAX_FORMATTED);
        let other = markdown::hidden_with("text", &[], reason).expect("a short one");
        assert_eq!(message.body, other.body, "the body tells of the text");
    }
});

/// What holds of every message made from `draft`.
fn check(draft: &str, message: &Outgoing) {
    match &message.html {
        None => assert_eq!(message.body, draft, "a plain message is the draft"),
        Some(html) => {
            assert!(html.len() + message.body.len() <= markdown::MAX_FORMATTED);
            // The message search reads it back.
            let _ = markdown::without_spoilers(html);
            // A room's topic is read back within bounds.
            let until = Instant::now() + Duration::from_millis(500);
            let _ = markdown::said_within(html, 10_000, until);
            // A mention's stand-in is for the parser alone.
            let stand_in = |c: &char| ('\u{F0000}'..='\u{FFFFD}').contains(c);
            if !draft.contains(|c| stand_in(&c)) {
                assert!(!html.contains(|c| stand_in(&c)), "a stand-in is left");
                assert!(!message.body.contains(|c| stand_in(&c)), "in the body");
            }
            if html.contains("<span data-mx-spoiler>") {
                assert!(message.body.contains("[Spoiler]"), "a spoiler unsaid");
            } else {
                assert_eq!(message.body, draft, "the body is the draft");
            }
        }
    }
}

/// The words of `draft` that begin with `@`, each a mention of a person, and
/// with `#`, each one without a link, as one of the whole room is.
fn named(draft: &str) -> Vec<Named> {
    let mut named = Vec::new();
    let mut at = 0;
    for word in draft.split_inclusive(char::is_whitespace) {
        let text = word.trim_end();
        if text.starts_with(['@', '#']) {
            named.push(Named {
                range: at..at + text.len(),
                href: text.starts_with('@').then(|| CAROL.to_owned()),
            });
        }
        at += word.len();
    }
    named
}
