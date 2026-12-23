// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which face each grapheme cluster is drawn in (component 50, EP-1 to EP-6
//! and EP-8), from the sentences of
//! [D133 and D212](../../../../docs/architecture.md#decision-records) and not
//! from the specification functions, through the step that gives a text its
//! faces. The clusters are the standard's: `unicode-segmentation` splits the
//! texts and `unicode-properties` tells the characters apart.

use std::ops::Range;

use kyubi_core::emoji::{EmojiPlatform, TextKind, emoji_runs};
use kyubi_settings::groups::EmojiStyle;
use proptest::prelude::*;
use unicode_properties::UnicodeEmoji as _;
use unicode_segmentation::UnicodeSegmentation as _;

use super::{
    BLOBMOJI, NEWER, NOTO, OPENMOJI, SYSTEM, TWEMOJI, chars, family as face_family, overrides_with,
    setting,
};

const STYLES: [EmojiStyle; 5] = [
    EmojiStyle::System,
    EmojiStyle::Twemoji,
    EmojiStyle::OpenMoji,
    EmojiStyle::Noto,
    EmojiStyle::Blobmoji,
];

fn platforms() -> impl Iterator<Item = EmojiPlatform> {
    [(false, false), (false, true), (true, false), (true, true)]
        .into_iter()
        .map(|(bundled_colour, system_flags)| EmojiPlatform {
            bundled_colour,
            system_flags,
        })
}

/// "Emoji when its first character has `Emoji=Yes`, the next is not
/// `U+FE0E`, and either the first has `Emoji_Presentation=Yes`, or the next
/// is `U+FE0F`, or the cluster holds a keycap, an emoji modifier, a
/// zero-width joiner or a tag character"; in a reaction key, any whose first
/// character is no ASCII one.
fn is_emoji(cluster: &str, kind: TextKind) -> bool {
    let mut chars = cluster.chars();
    let first = chars.next().expect("a cluster has a character");
    let next = chars.next();
    let newer = NEWER.contains(&first);
    if !(first.is_emoji_char() || newer) || next == Some('\u{fe0e}') {
        return false;
    }
    // The property as the crate prints it, apart from the shell's reading.
    let status = format!("{:?}", first.emoji_status());
    let key = matches!(kind, TextKind::ReactionKey) && !first.is_ascii();
    key || newer
        || status.starts_with("EmojiPresentation")
        || next == Some('\u{fe0f}')
        || cluster.contains(|c| {
            matches!(c, '\u{20e3}' | '\u{1f3fb}'..='\u{1f3ff}' | '\u{200d}' | '\u{e0020}'..='\u{e007f}')
        })
}

/// "Two regional indicators, or `U+1F3F4` followed by tag characters."
fn is_flag(cluster: &str) -> bool {
    let regional = |c: &char| ('\u{1f1e6}'..='\u{1f1ff}').contains(c);
    let mut chars = cluster.chars();
    match (chars.next(), chars.next()) {
        (Some('\u{1f3f4}'), Some(next)) => ('\u{e0020}'..='\u{e007f}').contains(&next),
        (Some(first), Some(next)) => regional(&first) && regional(&next),
        _ => false,
    }
}

fn family(
    cluster: &str,
    kind: TextKind,
    style: EmojiStyle,
    platform: EmojiPlatform,
) -> Option<&'static str> {
    if !is_emoji(cluster, kind) {
        return None;
    }
    if !platform.bundled_colour {
        return Some(SYSTEM);
    }
    Some(match style {
        EmojiStyle::System if is_flag(cluster) && !platform.system_flags => TWEMOJI,
        EmojiStyle::System => SYSTEM,
        EmojiStyle::Twemoji => TWEMOJI,
        EmojiStyle::OpenMoji => OPENMOJI,
        EmojiStyle::Noto => NOTO,
        EmojiStyle::Blobmoji => BLOBMOJI,
    })
}

/// The stretches of `text` in an emoji face: neighbours of one face are one.
fn wanted(
    text: &str,
    kind: TextKind,
    style: EmojiStyle,
    platform: EmojiPlatform,
) -> Vec<(Range<usize>, String)> {
    let mut out: Vec<(Range<usize>, String)> = Vec::new();
    for (at, cluster) in text.grapheme_indices(true) {
        let Some(face) = family(cluster, kind, style, platform) else {
            continue;
        };
        let end = at + cluster.len();
        match out.last_mut() {
            Some((range, last)) if range.end == at && last == face => range.end = end,
            _ => out.push((at..end, face.to_owned())),
        }
    }
    out
}

fn check(text: &str, kind: TextKind, style: EmojiStyle, platform: EmojiPlatform) {
    let drawn: Vec<(Range<usize>, String)> = overrides_with(text, kind, style, platform)
        .into_iter()
        .map(|(range, face)| (range, face.to_string()))
        .collect();
    assert_eq!(
        drawn,
        wanted(text, kind, style, platform),
        "{}",
        text.escape_unicode()
    );

    // The core's own runs: "consecutive clusters with the same face are one
    // run", which hold the text and end only where a cluster does.
    let runs = emoji_runs(&chars(text), kind, setting(style), platform);
    let mut faces = Vec::new();
    for run in &runs {
        assert!(run.chars > 0, "an empty run: {}", text.escape_unicode());
        faces.extend(std::iter::repeat_n(face_family(run.face), run.chars));
    }
    let each: Vec<Option<&'static str>> = text
        .graphemes(true)
        .flat_map(|cluster| {
            let face = family(cluster, kind, style, platform);
            cluster.chars().map(move |_| face)
        })
        .collect();
    assert_eq!(faces, each, "{}", text.escape_unicode());
    let same = |pair: &[kyubi_core::emoji::Run]| match pair {
        [a, b] => face_family(a.face) == face_family(b.face),
        _ => false,
    };
    assert!(!runs.windows(2).any(same), "{}", text.escape_unicode());
}

/// Under every setting, on every platform, as text and as a reaction.
fn check_all(text: &str) {
    for kind in [TextKind::Prose, TextKind::ReactionKey] {
        for style in STYLES {
            for platform in platforms() {
                check(text, kind, style, platform);
            }
        }
    }
}

/// One of each kind of sequence in Unicode's `emoji-test.txt`, characters
/// that are text by themselves, and what is no emoji at all.
const SAMPLES: [&str; 40] = [
    "\u{1f600}",
    "\u{1f600}\u{fe0e}",
    "\u{1f600}\u{fe0f}",
    "\u{2764}",
    "\u{2764}\u{fe0f}",
    "\u{2764}\u{fe0e}",
    "\u{2764}\u{1f3fd}",
    "\u{263a}",
    "\u{263a}\u{fe0f}",
    "\u{2122}",
    "\u{2122}\u{fe0f}",
    "1",
    "1\u{fe0f}",
    "1\u{fe0e}",
    "1\u{fe0f}\u{20e3}",
    "1\u{20e3}",
    "#\u{fe0f}\u{20e3}",
    "*\u{fe0f}\u{20e3}",
    "a\u{20e3}",
    "\u{1f44d}\u{1f3fd}",
    "\u{261d}\u{1f3fb}",
    "\u{1f3fb}",
    "\u{2764}\u{fe0f}\u{200d}\u{1f525}",
    "\u{2764}\u{200d}\u{1f525}",
    "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
    "\u{1f3f3}\u{fe0f}\u{200d}\u{1f308}",
    "\u{1f3f4}\u{200d}\u{2620}\u{fe0f}",
    "\u{1f3f4}",
    "\u{1f3f4}\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}",
    "\u{1f1ef}\u{1f1f5}",
    "\u{1f1ef}",
    "\u{1f1ef}\u{1f1f5}\u{1f1ef}",
    "\u{1f6d8}",
    "\u{1fafa}\u{1f3ff}",
    "\u{1f6d8}\u{fe0e}",
    "e\u{301}",
    "\u{ac00}",
    "\u{200d}",
    "\u{fe0f}",
    "a\u{fe0f}",
];

#[test]
fn every_sample_alone_and_beside_every_other() {
    for first in SAMPLES {
        check_all(first);
        check_all(&format!("a {first} b"));
        for second in SAMPLES {
            check_all(&format!("{first}{second}"));
        }
    }
}

/// D133's reason and the audit's two exceptions, in values.
#[test]
fn the_heart_and_the_exceptions() {
    use TextKind::{Prose, ReactionKey};

    let drawn = |text: &str, kind| {
        let platform = EmojiPlatform {
            bundled_colour: true,
            system_flags: false,
        };
        !overrides_with(text, kind, EmojiStyle::Twemoji, platform).is_empty()
    };
    assert!(drawn("\u{2764}\u{fe0f}", Prose));
    assert!(!drawn("\u{2764}", Prose));
    assert!(drawn("\u{2764}", ReactionKey));
    assert!(!drawn("\u{2764}\u{fe0e}", ReactionKey));
    assert!(!drawn("\u{1f600}\u{fe0e}", Prose));
    assert!(drawn("\u{2764}\u{1f3fd}", Prose));
    assert!(!drawn("1", ReactionKey));
    assert!(drawn("1\u{fe0f}\u{20e3}", Prose));
}

/// Every character with `Emoji=Yes`, alone and before each mark.
#[test]
fn every_emoji_character_before_every_mark() {
    let platform = EmojiPlatform {
        bundled_colour: true,
        system_flags: false,
    };
    let all: Vec<char> = ('\0'..='\u{1ffff}')
        .filter(|c| c.is_emoji_char() || NEWER.contains(c))
        .collect();
    assert!(all.len() > 1_400, "{}", all.len());
    let marks = [
        "",
        "\u{fe0e}",
        "\u{fe0f}",
        "\u{20e3}",
        "\u{fe0f}\u{20e3}",
        "\u{1f3fd}",
        "\u{200d}\u{2764}",
        "\u{e0067}\u{e007f}",
        // The ends of the two ranges, and what stands beside them.
        "\u{e0020}",
        "\u{e007f}",
        "\u{e001f}",
        "\u{e0080}",
        "\u{1f3fb}",
        "\u{1f3ff}",
        "\u{1f3fa}",
        "\u{1f400}",
        "\u{301}",
        "a",
    ];
    for c in all {
        for mark in marks {
            let text = format!("{c}{mark}");
            for kind in [TextKind::Prose, TextKind::ReactionKey] {
                check(&text, kind, EmojiStyle::System, platform);
                check(&text, kind, EmojiStyle::OpenMoji, platform);
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2_000, .. ProptestConfig::default() })]

    #[test]
    fn random_texts(
        parts in proptest::collection::vec(
            prop_oneof![
                4 => proptest::sample::select(&SAMPLES[..]).prop_map(str::to_owned),
                1 => "[a-z0-9 #*]{1,4}",
                1 => any::<char>().prop_map(String::from),
            ],
            0..12,
        ),
        style in 0_usize..5,
        platform in 0_usize..4,
        key in any::<bool>(),
    ) {
        let kind = if key { TextKind::ReactionKey } else { TextKind::Prose };
        let platform = platforms().nth(platform).expect("four platforms");
        check(&parts.concat(), kind, STYLES[style], platform);
    }
}
