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
//! coloured stretch is whole characters of the draft.

#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/kyubi-matrix/src/markdown.rs"]
mod markdown;

fuzz_target!(|data: &[u8]| {
    let Ok(draft) = std::str::from_utf8(data) else {
        return;
    };
    if let Ok(message) = markdown::render(draft) {
        match message.html {
            None => assert_eq!(message.body, draft, "a plain message is the draft"),
            Some(html) => {
                assert!(html.len() + message.body.len() <= markdown::MAX_FORMATTED);
                if html.contains("<span data-mx-spoiler>") {
                    assert!(message.body.contains("[Spoiler]"), "a spoiler unsaid");
                } else {
                    assert_eq!(message.body, draft, "the body is the draft");
                }
            }
        }
    }
    for (range, _) in markdown::marks(draft) {
        assert!(draft.get(range).is_some_and(|text| !text.is_empty()));
    }
});
