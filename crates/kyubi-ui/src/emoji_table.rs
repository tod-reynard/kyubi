// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Every emoji by its names, for the composer's completion and the emoji
//! picker ([D411](../../../docs/architecture.md#decision-records)). The
//! table is the `emojis` crate's: Unicode's names and groups, and GitHub's
//! short codes. `workspace/emoji_search.rs` looks in it for what is typed
//! (D517).

use std::collections::HashMap;
use std::sync::OnceLock;

use emojis::{Emoji, SkinTone};

use crate::palette::fold;

/// The common emoji, the most used first, each with more words that find it.
const COMMON: &[(&str, &str)] = &[
    ("\u{1f44d}", "thumbs up, yes, agree"),
    ("\u{2764}\u{fe0f}", "heart, love"),
    ("\u{1f602}", "tears of joy, laugh"),
    ("\u{1f389}", "party popper, congratulations"),
    ("\u{1f44e}", "thumbs down, no, disagree"),
    ("\u{1f440}", "eyes, looking"),
    ("\u{2705}", "check mark, done"),
    ("\u{1f64f}", "folded hands, thanks, please"),
    ("\u{1f525}", "fire"),
    ("\u{1f680}", "rocket, ship"),
    ("\u{1f60a}", "smile, happy"),
    ("\u{1f604}", "grin"),
    ("\u{1f609}", "wink"),
    ("\u{1f60d}", "heart eyes"),
    ("\u{1f914}", "thinking, hmm"),
    ("\u{1f615}", "confused"),
    ("\u{1f62e}", "surprised, wow"),
    ("\u{1f622}", "crying, sad"),
    ("\u{1f62d}", "sobbing"),
    ("\u{1f621}", "angry"),
    ("\u{1f605}", "nervous laugh, sweat"),
    ("\u{1f643}", "upside-down face"),
    ("\u{1f644}", "rolling eyes"),
    ("\u{1f937}", "shrug"),
    ("\u{1f926}", "facepalm"),
    ("\u{1f44f}", "clapping hands, applause"),
    ("\u{1f64c}", "raised hands, hooray"),
    ("\u{1f44b}", "waving hand, hello, goodbye"),
    ("\u{1f44c}", "ok hand"),
    ("\u{1f91d}", "handshake, deal"),
    ("\u{1f4aa}", "flexed arm, strong"),
    ("\u{1f4af}", "hundred"),
    ("\u{2b50}", "star"),
    ("\u{2728}", "sparkles"),
    ("\u{1f4a1}", "light bulb, idea"),
    ("\u{2753}", "question mark"),
    ("\u{2757}", "exclamation mark"),
    ("\u{274c}", "cross mark, wrong"),
    ("\u{26a0}\u{fe0f}", "warning"),
    ("\u{23f3}", "hourglass, waiting"),
    ("\u{2795}", "plus one"),
    ("\u{2615}", "coffee"),
    ("\u{1f37b}", "beer, cheers"),
    ("\u{1f98a}", "fox"),
];

/// The common emoji, as the picker shows them while none was picked.
pub(crate) fn common() -> Vec<&'static Emoji> {
    let known = COMMON.iter().take(18);
    known.filter_map(|(text, _)| emojis::get(text)).collect()
}

/// The skin tones a person picks from, and their names. An emoji of two
/// people gets the one tone for both.
pub(crate) const TONES: [(SkinTone, &str); 6] = [
    (SkinTone::Default, "none"),
    (SkinTone::Light, "light"),
    (SkinTone::MediumLight, "medium-light"),
    (SkinTone::Medium, "medium"),
    (SkinTone::MediumDark, "medium-dark"),
    (SkinTone::Dark, "dark"),
];

/// `emoji` in the tone at place `tone` of [`TONES`], or as it is where it
/// has no tones. The newest characters stay plain too: a system's emoji font
/// that lacks one still has the tones, and draws the tone as a square behind
/// the emoji of another font.
pub(crate) fn toned(emoji: &'static Emoji, tone: usize) -> &'static Emoji {
    let newest = emoji.as_str().starts_with(crate::emoji::NEWER);
    TONES
        .get(tone)
        .filter(|_| !newest)
        .and_then(|(tone, _)| emoji.with_skin_tone(*tone))
        .unwrap_or(emoji)
}

/// The short code of `emoji`, which is the same in every tone, or its name.
pub(crate) fn code(emoji: &'static Emoji) -> &'static str {
    let plain = toned(emoji, 0);
    plain.shortcode().unwrap_or(plain.name())
}

/// What an emoji is found by, case-folded: a short code, and its name with the
/// words of [`COMMON`].
pub(crate) type Entry = (Vec<u32>, Vec<u32>, &'static Emoji);

/// A short code or what was typed for one, case-folded, with a space for each
/// `_` and `-` but a `-` it begins with, which is a sign of its own (`-1`).
pub(crate) fn plain_code(text: &str) -> Vec<u32> {
    let (sign, rest) = text.split_at(usize::from(text.starts_with('-')));
    fold(&format!("{sign}{}", rest.replace(['_', '-'], " ")))
}

/// An entry for each short code, as [`plain_code`] has it, and one for each emoji without a short code, by its name.
pub(crate) fn entries() -> &'static [Entry] {
    static ENTRIES: OnceLock<Vec<Entry>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        let common: HashMap<&str, &str> = COMMON
            .iter()
            .filter_map(|(text, words)| Some((emojis::get(text)?.as_str(), *words)))
            .collect();
        let mut entries = Vec::new();
        for emoji in emojis::iter() {
            let more = common.get(emoji.as_str()).copied().unwrap_or_default();
            let other = fold(&format!("{}, {more}", emoji.name()));
            let mut codes = emoji.shortcodes().peekable();
            if codes.peek().is_none() {
                entries.push((fold(emoji.name()), other, emoji));
                continue;
            }
            for code in codes {
                entries.push((plain_code(code), other.clone(), emoji));
            }
        }
        entries
    })
}

/// The emoji whose short code is `code`, in any case.
pub(crate) fn with_code(code: &str) -> Option<&'static Emoji> {
    let code = code.to_lowercase();
    emojis::iter().find(|emoji| emoji.shortcodes().any(|known| known == code))
}

#[cfg(test)]
mod tests {
    use super::with_code;

    #[test]
    fn a_tone_goes_on_the_emoji_that_have_it() {
        let toned = |text: &str, tone| {
            let emoji = emojis::get(text).expect("an emoji");
            super::toned(emoji, tone).as_str()
        };
        assert_eq!(toned("👍", 0), "👍");
        assert_eq!(toned("👍", 3), "👍🏽");
        assert_eq!(toned("👍🏽", 5), "👍🏿");
        assert_eq!(toned("👍🏽", 0), "👍");
        assert_eq!(toned("🎉", 3), "🎉");
        // Two people get it both, and no place is outside the table.
        assert_eq!(toned("🤝", 1), "🤝🏻");
        assert_eq!(toned("👍", 6), "👍");
        // New in Emoji 18.
        assert_eq!(toned("\u{1faf9}", 3), "\u{1faf9}");
    }

    #[test]
    fn the_table_holds_every_emoji_by_its_codes() {
        assert_eq!(with_code("Tada").map(emojis::Emoji::as_str), Some("🎉"));
        assert_eq!(with_code("tad"), None);
        for (code, plain) in [("Non-potable_water", "non potable water"), ("-1", "-1")] {
            assert_eq!(super::plain_code(code), crate::palette::fold(plain));
        }
        assert_eq!(super::common().len(), 18);
        assert!(
            super::COMMON.iter().all(|(text, _)| {
                emojis::get(text).is_some_and(|emoji| emoji.as_str() == *text)
            })
        );
        let all: std::collections::HashSet<_> =
            super::entries().iter().map(|(.., e)| e.as_str()).collect();
        assert_eq!(all.len(), emojis::iter().count());
    }
}
