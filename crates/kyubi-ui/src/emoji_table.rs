// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Every emoji by its names, for the composer's completion and the emoji
//! picker ([D411](../../../docs/architecture.md#decision-records)). The
//! table is the `emojis` crate's: Unicode's names and groups, and GitHub's
//! short codes. The order for a query is the core's `keys::rank`.

use std::collections::HashSet;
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

/// One of the names an emoji is found by.
type Named = (Vec<Vec<u32>>, Vec<&'static Emoji>);

/// The short codes, and the emoji each stands for.
fn codes() -> &'static Named {
    static CODES: OnceLock<Named> = OnceLock::new();
    CODES.get_or_init(|| {
        emojis::iter()
            .flat_map(|emoji| emoji.shortcodes().map(move |code| (fold(code), emoji)))
            .unzip()
    })
}

/// Unicode's names and the words of [`COMMON`], and the emoji each names.
fn names() -> &'static Named {
    static NAMES: OnceLock<Named> = OnceLock::new();
    NAMES.get_or_init(|| {
        let words = COMMON.iter().filter_map(|(text, words)| {
            let emoji = emojis::get(text)?;
            Some((fold(words), emoji))
        });
        emojis::iter()
            .map(|emoji| (fold(emoji.name()), emoji))
            .chain(words)
            .unzip()
    })
}

/// The emoji of `of` whose name `query` stands in, the best first and each
/// once. A name holds the query as it is typed: with some two thousand
/// names, letters scattered over one would match too many.
fn found(query: &str, (folded, emoji): &'static Named) -> Vec<&'static Emoji> {
    let query = fold(query);
    let holds =
        |name: &&Vec<u32>| query.is_empty() || name.windows(query.len()).any(|w| w == query);
    let (names, places): (Vec<Vec<u32>>, Vec<usize>) = folded
        .iter()
        .zip(0..)
        .filter(|(name, _)| holds(name))
        .map(|(name, place)| (name.clone(), place))
        .unzip();
    let mut seen = HashSet::new();
    kyubi_core::keys::rank(&query, &names)
        .into_iter()
        .filter_map(|at| emoji.get(*places.get(at)?).copied())
        .filter(|emoji| seen.insert(emoji.as_str()))
        .collect()
}

/// The emoji whose short code `query` stands in.
pub(crate) fn by_code(query: &str) -> Vec<&'static Emoji> {
    found(query, codes())
}

/// The emoji whose short code is `code`, in any case.
pub(crate) fn with_code(code: &str) -> Option<&'static Emoji> {
    let code = fold(code);
    let (names, emoji) = codes();
    let at = names.iter().position(|name| *name == code)?;
    emoji.get(at).copied()
}

/// The emoji whose short code or name `query` stands in, those by their
/// short code first.
pub(crate) fn by_any_name(query: &str) -> Vec<&'static Emoji> {
    // A short code has `_` where a person types a space.
    let mut all = found(&query.trim().replace(' ', "_"), codes());
    let seen: HashSet<&str> = all.iter().map(|emoji| emoji.as_str()).collect();
    let named = found(query.trim(), names());
    all.extend(named.into_iter().filter(|e| !seen.contains(e.as_str())));
    all
}

#[cfg(test)]
mod tests {
    use super::{by_any_name, by_code, with_code};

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
    fn an_emoji_is_found_by_its_names() {
        let texts = |found: Vec<&'static emojis::Emoji>| -> Vec<&str> {
            found.into_iter().map(emojis::Emoji::as_str).collect()
        };
        assert_eq!(texts(by_code("tada")), ["🎉"]);
        assert_eq!(texts(by_code("Tada")), ["🎉"]);
        assert_eq!(texts(by_code("+1"))[0], "👍");
        assert_eq!(with_code("Tada").map(emojis::Emoji::as_str), Some("🎉"));
        assert_eq!(with_code("tad"), None);
        assert_eq!(texts(by_code("flag_jp")).len(), 0);
        assert_eq!(texts(by_code("no such emoji")).len(), 0);
        assert!(texts(by_code("heart")).contains(&"❤\u{FE0F}"));
        // `joy` is the code of one and in the name of others.
        assert_eq!(texts(by_any_name("joy"))[0], "😂");
        assert!(texts(by_any_name("tears of joy")).contains(&"😂"));
        assert!(texts(by_any_name("heart eyes")).contains(&"😍"));
        assert!(texts(by_any_name("agree")).contains(&"👍"));
        assert_eq!(super::common().len(), 18);
        assert!(
            super::COMMON.iter().all(|(text, _)| {
                emojis::get(text).is_some_and(|emoji| emoji.as_str() == *text)
            })
        );
        let all = texts(by_any_name(""));
        assert_eq!(all.len(), emojis::iter().count());
    }
}
