// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of how a pack's event is read: what a stranger wrote in it is cut
//! to size, and one picture that makes no sense leaves the others. Which
//! packs a room has is tested in `tests/image_packs.rs`.

use serde_json::{Value, json};

use super::{Content, NAME, code, label, pack_event, stated};
use crate::account::rows::Keys;

#[test]
fn a_shortcode_is_one_word_without_colons() {
    let code = |text: &str| code(text).map(|code| code.to_string());
    assert_eq!(code(":cat:").as_deref(), Some("cat"));
    assert_eq!(code("a b\n:c\u{7}").as_deref(), Some("abc"));
    assert_eq!(code(" : "), None);
    let long = code(&"é".repeat(3 * NAME)).expect("a name");
    assert_eq!(long.chars().count(), NAME);
}

#[test]
fn a_label_is_one_short_line() {
    let label = |text: &str, most| label(text, most).map(|label| label.to_string());
    assert_eq!(
        label("  two\n\u{3000}words ", 50).as_deref(),
        Some("two words")
    );
    assert_eq!(label("two words", 5).as_deref(), Some("two w"));
    assert_eq!(label(" \t", 5), None);
}

#[test]
fn a_picture_that_makes_no_sense_leaves_the_others() {
    let content = json!({
        "images": {
            "good": { "url": "mxc://hs.test/good", "body": 7, "usage": "sticker" },
            "no address": {},
            "not an object": 3,
            "elsewhere": { "url": "https://hs.test/x" },
            "::": { "url": "mxc://hs.test/nameless" },
        },
        "pack": "odd",
    });
    let content = Content::of(&content).expect("a pack");
    let images = content.images(&Keys::default());
    let [good] = &images[..] else {
        panic!("one picture, not {}", images.len());
    };
    assert_eq!((&*good.shortcode, &*good.description), ("good", "good"));
    assert!(good.emoji && good.sticker);
    assert!(content.name().is_none());
}

#[test]
fn only_a_pack_with_pictures_counts() {
    for content in [
        json!({}),
        json!({ "images": {} }),
        json!({ "images": [] }),
        json!([]),
    ] {
        assert!(Content::of(&content).is_none(), "{content}");
    }
    let event = |kind: &str| {
        json!({
            "type": kind,
            "state_key": "k",
            "content": { "images": { "a": { "url": "mxc://hs.test/a" } } },
        })
        .to_string()
    };
    assert!(pack_event(&event("a"), "a").is_some_and(|(key, _)| key == "k"));
    assert!(pack_event(&event("a"), "b").is_none());
}

/// A sticker passes on numbers that make sense and a known type, whatever
/// the pack holds.
#[test]
fn what_a_pack_states_of_a_file_is_numbers_and_a_known_type() {
    let read = |info: &Value| stated(Some(info));
    let all = read(&json!({ "w": 1, "h": 2, "size": 3, "mimetype": "image/webp", "x": "y" }));
    assert_eq!(all.width.zip(all.height).zip(all.bytes), Some(((1, 2), 3)));
    assert_eq!(all.mimetype, Some("image/webp"));
    let odd = json!({ "w": 0, "h": -1, "size": 1u64 << 40, "mimetype": "text/x-name" });
    assert_eq!(read(&odd), super::Stated::default());
    assert_eq!(stated(None), super::Stated::default());
}
