// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a typed short code finds among Unicode's emoji and the pictures of
//! the image packs, for the composer's completion and the emoji picker
//! ([D517](../../../../docs/architecture.md#decision-records)). What finds an
//! emoji, and how well, is the core's `emoji_search` (ES-1 to ES-8). This
//! file gathers the names, and puts equals in their order: what is used
//! first, and then the shorter name.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use emojis::Emoji;
use gpui::SharedString;
use kyubi_matrix::account::image_packs::{ImagePack, PackImage};
use kyubi_matrix::account::reactions::unicode_emoji;

use super::Workspace;
use crate::emoji_table::{self, plain_code, toned};
use crate::matching::best_emoji;

/// An emoji that was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Found {
    Emoji(&'static Emoji),
    /// A picture of a pack: the pack's place among the packs, and the
    /// picture's in it.
    Picture(usize, usize),
}

/// Among what is searched, and by what.
pub(super) struct Search<'a> {
    /// Whether Unicode's emoji are among it.
    pub(super) unicode: bool,
    pub(super) packs: &'a [ImagePack],
    pub(super) takes: fn(&PackImage) -> bool,
    /// Whether names and descriptions find an emoji beside its short code.
    pub(super) words: bool,
    /// What was used, the best first: [`Workspace::used_emoji`].
    pub(super) used: &'a [SharedString],
}

/// Where an entry stands among equals, the smallest first: an emoji of
/// Unicode's called exactly what was typed, then by its place among the used
/// ones, the length of its name, and Unicode's before a custom one.
type Place = (Reverse<bool>, usize, usize, bool);

/// What finds an entry, and what it is: its place among equals, its name and
/// its other text, and the emoji.
type Entry = (Place, (Vec<u32>, Vec<u32>), Found);

impl Search<'_> {
    /// What `query` finds, the best first and each emoji once, with whether
    /// it is near what was typed: near enough for `enter` to take it.
    pub(super) fn found(&self, query: &str) -> Vec<(Found, bool)> {
        let query = plain_code(query.trim());
        let used: HashMap<&str, usize> = self
            .used
            .iter()
            .enumerate()
            .rev()
            .map(|(place, key)| (key.as_ref(), place))
            .collect();
        let place = |key: &str, name: &[u32], custom: bool| -> Place {
            let whole = !custom && name == query;
            let used = used.get(key).copied().unwrap_or(usize::MAX);
            (Reverse(whole), used, name.len(), custom)
        };
        let mut entries: Vec<Entry> = Vec::new();
        if self.unicode {
            for (name, words, emoji) in emoji_table::entries() {
                if !self.words && emoji.shortcode().is_none() {
                    continue;
                }
                let words = if self.words { words.as_slice() } else { &[] };
                entries.push((
                    place(emoji.as_str(), name, false),
                    (name.clone(), words.to_vec()),
                    Found::Emoji(emoji),
                ));
            }
        }
        for (n, pack) in self.packs.iter().enumerate() {
            let images = pack.images.iter().enumerate();
            for (at, image) in images.filter(|(_, image)| (self.takes)(image)) {
                let name = plain_code(&image.shortcode);
                let words = if self.words { &*image.description } else { "" };
                entries.push((
                    place(&image.uri, &name, true),
                    (name, plain_code(words)),
                    Found::Picture(n, at),
                ));
            }
        }
        entries.sort_by_key(|(place, ..)| *place);
        let (texts, all): (Vec<_>, Vec<_>) = entries
            .into_iter()
            .map(|(_, texts, one)| (texts, one))
            .unzip();
        let mut emoji = HashSet::new();
        let mut pictures = HashSet::new();
        best_emoji(&query, texts)
            .into_iter()
            .filter_map(|found| Some((*all.get(found.entry)?, found.near)))
            .filter(|(one, _)| match one {
                Found::Emoji(one) => emoji.insert(one.as_str()),
                Found::Picture(n, at) => self
                    .packs
                    .get(*n)
                    .and_then(|pack| pack.images.get(*at))
                    .is_some_and(|image| pictures.insert(image.picture)),
            })
            .collect()
    }
}

/// The first `shown` of `found`, where near pictures keep up to half of the
/// places if there are more of Unicode's emoji than fit beside them.
pub(super) fn shared(found: Vec<(Found, bool)>, shown: usize) -> Vec<(Found, bool)> {
    let near = |(one, near): &&(Found, bool)| *near && matches!(one, Found::Picture(..));
    let kept = found.iter().filter(near).count().min(shown / 2);
    let mut left = shown - kept;
    let mut found: Vec<_> = found
        .into_iter()
        .filter(|(one, _)| {
            matches!(one, Found::Picture(..)) || {
                let fits = left > 0;
                left = left.saturating_sub(1);
                fits
            }
        })
        .collect();
    found.truncate(shown);
    found
}

impl Workspace {
    /// The emoji that were used, the best first: those picked in this
    /// window, and behind them what `account` sends most as a reaction
    /// (D516). Unicode's without a skin tone, and custom ones by their
    /// address.
    pub(super) fn used_emoji(&self, account: usize) -> Vec<SharedString> {
        let picked = self.recent_emoji.iter().map(|emoji| emoji.as_str().into());
        let mut used: Vec<SharedString> = picked.collect();
        let most = self.accounts.get(account).map(|model| &model.most_used);
        for key in most.into_iter().flatten() {
            let key = match unicode_emoji(key) {
                Some(emoji) => toned(emoji, 0).as_str().into(),
                None => SharedString::from(Arc::clone(key)),
            };
            if !used.contains(&key) {
                used.push(key);
            }
        }
        used
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use kyubi_matrix::account::image_packs::{ImagePack, PackImage, Stated};
    use kyubi_matrix::account::previews::PreviewKey;

    use super::{Found, Search, shared};

    fn pack(images: &[(u64, &str, &str, bool)]) -> ImagePack {
        let images = images
            .iter()
            .map(|(key, name, description, emoji)| PackImage {
                uri: format!("mxc://example.org/{key}").into(),
                picture: PreviewKey(*key),
                shortcode: (*name).into(),
                description: (*description).into(),
                emoji: *emoji,
                sticker: !emoji,
                stated: Stated::default(),
            });
        ImagePack {
            name: None::<Arc<str>>,
            own: false,
            images: images.collect(),
        }
    }

    /// What is found, with a `?` behind what is not near.
    fn texts(search: &Search<'_>, query: &str) -> Vec<String> {
        let found = search.found(query).into_iter();
        found
            .map(|(one, near)| {
                let text = match one {
                    Found::Emoji(emoji) => emoji.as_str().to_owned(),
                    Found::Picture(n, at) => search.packs[n].images[at].shortcode.to_string(),
                };
                if near { text } else { format!("{text}?") }
            })
            .collect()
    }

    /// The composer's search among Unicode's emoji.
    const CODES: Search<'static> = Search {
        unicode: true,
        packs: &[],
        takes: |image| image.emoji,
        words: false,
        used: &[],
    };

    /// The picker's.
    const WORDS: Search<'static> = Search {
        words: true,
        ..CODES
    };

    #[test]
    fn an_emoji_is_found_by_its_names() {
        assert_eq!(texts(&CODES, "tada"), ["🎉"]);
        assert_eq!(texts(&CODES, " Tada"), ["🎉"]);
        assert_eq!(texts(&CODES, "+1")[0], "👍");
        assert_eq!(texts(&CODES, "-1"), ["👎"]);
        assert!(
            texts(&CODES, "flag_jp")
                .iter()
                .all(|text| text.ends_with('?'))
        );
        assert_eq!(texts(&CODES, "no such emoji").len(), 0);
        // Whole before a part, whichever of its names it is.
        assert_eq!(texts(&CODES, "heart")[0], "❤\u{FE0F}");
        assert_eq!(texts(&WORDS, "fire")[0], "🔥");
        let red = texts(&WORDS, "red");
        let place = |text: &str| red.iter().position(|one| one == text).expect("listed");
        assert!(place("❤\u{FE0F}") < place("💳"), "a word before a part");
        // `joy` is the code of one and in the name of others.
        assert_eq!(texts(&WORDS, "joy")[0], "😂");
        assert!(texts(&WORDS, "tears of joy").contains(&"😂".to_owned()));
        assert!(texts(&WORDS, "heart eyes").contains(&"😍".to_owned()));
        assert!(texts(&WORDS, "agree").contains(&"👍".to_owned()));
        assert_eq!(texts(&WORDS, "").len(), emojis::iter().count());
        // One separator is as good as another.
        assert_eq!(texts(&CODES, "t_rex"), texts(&CODES, "t-rex"));
        assert_eq!(texts(&CODES, "t_rex"), ["🦖"]);
    }

    /// What the owner asked for: letters left out, and a slip.
    #[test]
    fn a_mistyped_code_finds_its_emoji() {
        for (query, text) in [
            ("thmbup", "👍"),
            ("tda", "🎉"),
            ("hrt", "❤\u{FE0F}"),
            ("rckt", "🚀"),
            ("smle", "😄"),
        ] {
            assert_eq!(texts(&CODES, query)[0], text, "{query}");
        }
        for (query, text) in [
            ("thumsbup", "👍"),
            ("haert", "❤\u{FE0F}"),
            ("tadaa", "🎉"),
            ("smiel", "😄"),
            ("rokcet", "🚀"),
        ] {
            assert_eq!(texts(&CODES, query)[0], format!("{text}?"), "{query}");
        }
        // Smileys and words that are no codes.
        for query in ["xD", "PPP", "ppp"] {
            assert_eq!(texts(&CODES, query).len(), 0, "{query}");
        }
        assert!(!texts(&CODES, "tda").contains(&"🎂?".to_owned()));
    }

    /// Of equals the used one comes first, but nothing used stands before a
    /// better match.
    #[test]
    fn what_is_used_comes_first_among_equals() {
        let used = ["🥶".into(), "🎉".into()];
        let used = Search {
            used: &used,
            ..CODES
        };
        assert_ne!(texts(&CODES, "cld")[0], "🥶");
        assert_eq!(texts(&used, "cld")[0], "🥶");
        assert_eq!(texts(&used, "heart")[0], "❤\u{FE0F}");
    }

    /// A picture is found by its name before one by its description, once
    /// however many packs have it, and only where it is of use.
    #[test]
    fn a_picture_is_found_by_its_name_and_its_description() {
        let packs = [
            pack(&[
                (1, "sleepy", "a fox that sleeps", true),
                (2, "fox_sticker", "", false),
            ]),
            pack(&[(3, "fox", "", true), (4, "red_fox", "", true)]),
            pack(&[(3, "fox", "", true)]),
        ];
        let search = |unicode, words| Search {
            unicode,
            packs: &packs,
            words,
            ..CODES
        };
        assert_eq!(texts(&search(false, false), "FOX"), ["fox", "red_fox"]);
        assert_eq!(
            texts(&search(false, true), "fox"),
            ["fox", "red_fox", "sleepy"]
        );
        let stickers = Search {
            takes: |image| image.sticker,
            ..search(false, true)
        };
        assert_eq!(texts(&stickers, "fox"), ["fox_sticker"]);
        assert_eq!(texts(&stickers, "stikcer"), ["fox_sticker?"]);
        // Beside Unicode's fox face, the one called exactly that.
        assert_eq!(texts(&search(true, false), "fox")[..2], ["fox", "🦊"]);
        // With a letter left out, behind Unicode's of the same name.
        assert_eq!(texts(&search(true, false), "slepy")[..2], ["😪", "sleepy"]);
        // Unicode's emoji of the very name stands first.
        let tada = [pack(&[(5, "tada", "", true)])];
        let tada = Search {
            packs: &tada,
            ..CODES
        };
        assert_eq!(texts(&tada, "tada"), ["🎉", "tada"]);
    }

    /// Near pictures keep half of the menu, and the order stays.
    #[test]
    fn pictures_keep_half_of_a_full_menu() {
        let picture = |at| (Found::Picture(0, at), true);
        let emoji = emojis::iter().map(|emoji| (Found::Emoji(emoji), true));
        let emoji: Vec<_> = emoji.take(9).collect();
        let all = |pictures| -> Vec<_> {
            let pictures = (0..pictures).map(picture);
            emoji.iter().copied().chain(pictures).collect()
        };
        assert_eq!(shared(all(0), 8), emoji[..8]);
        let one = shared(all(1), 8);
        assert_eq!((one.len(), one[7]), (8, picture(0)));
        let many = shared(all(6), 8);
        assert_eq!(many[..4], emoji[..4]);
        assert_eq!(many[4..], [0, 1, 2, 3].map(picture));
        // One that is not near keeps no place.
        let mut far = emoji.clone();
        far.push((Found::Picture(0, 0), false));
        assert_eq!(shared(far, 8), emoji[..8]);
    }
}
