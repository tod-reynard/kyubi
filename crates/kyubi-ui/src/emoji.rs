// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Emoji drawn in an emoji face (D133, D212).
//!
//! The bundled text face, Source Sans 3, has its own glyphs for some
//! characters that are also emoji (`U+2764` among them) and ignores the
//! variation selector `U+FE0F`, and GPUI takes another face only for a
//! character the first one lacks. So this module finds the runs of a text
//! that are emoji and gives them an emoji face by name, through GPUI's
//! face overrides.
//!
//! Which clusters are emoji and which face each run takes is the core's
//! answer (`kyubi_core::emoji`, component 50 of `docs/verification.md`).
//! The shell supplies each character's code point, its `Emoji` and
//! `Emoji_Presentation` properties from `unicode-properties` and [`NEWER`],
//! and whether it starts a grapheme cluster from `unicode-segmentation`
//! (EX-3: Unicode tables owned by a library), then turns the answer's runs,
//! counted in characters, into byte ranges.

use std::ops::Range;
use std::sync::atomic::{AtomicU8, Ordering};

use gpui::{HighlightStyle, SharedString, StyledText};
use kyubi_core::emoji::{EmojiChar, EmojiPlatform, EmojiSetting, Face, TextKind, emoji_runs};
use kyubi_settings::groups::EmojiStyle;
use unicode_properties::{EmojiStatus, UnicodeEmoji as _};
use unicode_segmentation::UnicodeSegmentation as _;

use crate::assets::{BLOBMOJI, EMOJI_FAMILIES, NOTO, OPENMOJI, TWEMOJI};

/// The text size of a reaction under a message, in design pixels.
pub(crate) const REACTION_TEXT: f32 = 11.;
/// The line height of a reaction, in its text size. The box that cuts a
/// long key cuts whatever is drawn outside it too, so it is as high as the
/// tallest emoji (B168; `assets::tests::no_emoji_is_cut_in_a_reaction`).
pub(crate) const REACTION_LINE: f32 = 1.6;
/// The side of the picture of a custom reaction (D510), in design pixels: as
/// high as the box.
pub(crate) const REACTION_PICTURE: f32 = 17.;
/// What stands beside a reaction's key inside that box, in design pixels,
/// for an emoji a little wider than its advance.
pub(crate) const REACTION_PAD: f32 = 1.;

/// The character that keeps a custom emoji's place in a text (D510): the one
/// glyph of [`BLANK`](crate::assets::BLANK), as wide as an emoji. The picture
/// is painted over it (`workspace::custom_emoji`).
pub(crate) const PLACE: &str = "\u{f0004}";

/// The family name of the platform's own emoji face.
pub(crate) const SYSTEM: &str = if cfg!(windows) {
    "Segoe UI Emoji"
} else if cfg!(target_os = "macos") {
    "Apple Color Emoji"
} else {
    "Noto Color Emoji"
};

/// `appearance.icons.emoji` as of the window's last read of the settings: 0 for
/// `system`, 1 for `twemoji`, 2 for `openmoji`, 3 for `noto` and 4 for
/// `blobmoji`. Text is drawn in many
/// places that have no window at hand, and the setting has application
/// scope, so one value serves them all.
static STYLE: AtomicU8 = AtomicU8::new(0);

/// The number [`STYLE`] holds for a setting.
fn number(style: EmojiStyle) -> u8 {
    match style {
        EmojiStyle::System => 0,
        EmojiStyle::Twemoji => 1,
        EmojiStyle::OpenMoji => 2,
        EmojiStyle::Noto => 3,
        EmojiStyle::Blobmoji => 4,
    }
}

/// The setting a number of [`STYLE`] stands for.
fn from_number(number: u8) -> EmojiStyle {
    match number {
        1 => EmojiStyle::Twemoji,
        2 => EmojiStyle::OpenMoji,
        3 => EmojiStyle::Noto,
        4 => EmojiStyle::Blobmoji,
        _ => EmojiStyle::System,
    }
}

/// Records `appearance.icons.emoji`, which the next frame draws with.
pub(crate) fn set_style(style: EmojiStyle) {
    STYLE.store(number(style), Ordering::Relaxed);
}

/// `appearance.icons.emoji` as last recorded.
pub(crate) fn style() -> EmojiStyle {
    from_number(STYLE.load(Ordering::Relaxed))
}

/// The two facts of this platform the core's choice of face takes. A
/// bundled COLRv0 face was drawn in colour on Windows only with gpui-pre
/// 0.3.14; gpui 0.3.0 reads colour tables everywhere, which is untried
/// (`TODO.md`, "Draw the bundled emoji faces in colour on macOS and
/// Linux"). Segoe UI Emoji is the platform face without country flags
/// (D133).
pub(crate) fn platform() -> EmojiPlatform {
    EmojiPlatform {
        bundled_colour: cfg!(windows),
        system_flags: !cfg!(windows),
    }
}

/// The setting as the core takes it.
fn setting(style: EmojiStyle) -> EmojiSetting {
    match style {
        EmojiStyle::System => EmojiSetting::System,
        EmojiStyle::Twemoji => EmojiSetting::Twemoji,
        EmojiStyle::OpenMoji => EmojiSetting::OpenMoji,
        EmojiStyle::Noto => EmojiSetting::Noto,
        EmojiStyle::Blobmoji => EmojiSetting::Blobmoji,
    }
}

/// The family a face is drawn in; none for text, which keeps its face.
fn family(face: Face) -> Option<&'static str> {
    match face {
        Face::Text => None,
        Face::System => Some(SYSTEM),
        Face::Twemoji => Some(TWEMOJI),
        Face::OpenMoji => Some(OPENMOJI),
        Face::Noto => Some(NOTO),
        Face::Blobmoji => Some(BLOBMOJI),
    }
}

/// The characters new in Emoji 17.0 and 18.0, all with `Emoji=Yes` and
/// `Emoji_Presentation=Yes`. `unicode-properties` is held at Unicode 16
/// (`docs/verification.md`, component 50), which knows none of them, and
/// the bundled faces draw them (D212).
pub(crate) const NEWER: [char; 16] = [
    '\u{1f6d8}',
    '\u{1f6d9}',
    '\u{1fa8a}',
    '\u{1fa8b}',
    '\u{1fa8c}',
    '\u{1fa8d}',
    '\u{1fa8e}',
    '\u{1fac8}',
    '\u{1facc}',
    '\u{1facd}',
    '\u{1fadd}',
    '\u{1faea}',
    '\u{1faeb}',
    '\u{1faef}',
    '\u{1faf9}',
    '\u{1fafa}',
];

/// Whether a character has `Emoji=Yes`.
fn is_emoji(c: char) -> bool {
    c.is_emoji_char() || NEWER.contains(&c)
}

/// Whether a character has `Emoji_Presentation=Yes`.
fn has_emoji_presentation(c: char) -> bool {
    NEWER.contains(&c)
        || matches!(
            c.emoji_status(),
            EmojiStatus::EmojiPresentation
                | EmojiStatus::EmojiPresentationAndModifierBase
                | EmojiStatus::EmojiPresentationAndEmojiComponent
                | EmojiStatus::EmojiPresentationAndModifierAndEmojiComponent
        )
}

/// `text`'s characters as the core takes them: each with its code point,
/// its `Emoji` and `Emoji_Presentation` properties, and whether it starts
/// an extended grapheme cluster.
pub(crate) fn chars(text: &str) -> Vec<EmojiChar> {
    text.graphemes(true)
        .flat_map(|cluster| {
            cluster.chars().enumerate().map(|(at, c)| EmojiChar {
                code: u32::from(c),
                emoji: is_emoji(c),
                presentation: has_emoji_presentation(c),
                starts_cluster: at == 0,
            })
        })
        .collect()
}

/// The byte ranges of `text`, read as `kind`, to draw in an emoji face,
/// each with the face's family, in order and apart, under `style` on
/// `platform`.
pub(crate) fn overrides_with(
    text: &str,
    kind: TextKind,
    style: EmojiStyle,
    platform: EmojiPlatform,
) -> Vec<(Range<usize>, SharedString)> {
    // Every ASCII character is text: an ASCII digit, `#` or `*` is emoji
    // only with `U+FE0F` or `U+20E3` after it, and EP-8's reaction-key rule
    // leaves out codes below `0x80` (EP-4's ASCII clause holds for both
    // kinds).
    if text.is_ascii() {
        return Vec::new();
    }
    let runs = emoji_runs(&chars(text), kind, setting(style), platform);
    // The byte offset of each character, and the text's end.
    let bounds: Vec<usize> = text
        .char_indices()
        .map(|(at, _)| at)
        .chain(std::iter::once(text.len()))
        .collect();
    let last = bounds.len().saturating_sub(1);
    let mut out: Vec<(Range<usize>, SharedString)> = Vec::new();
    let mut from = 0usize;
    for run in runs {
        let to = from.saturating_add(run.chars).min(last);
        if let (Some(family), Some(&start), Some(&end)) =
            (family(run.face), bounds.get(from), bounds.get(to))
            && start < end
        {
            match out.last_mut() {
                Some((range, kept)) if range.end == start && kept.as_str() == family => {
                    range.end = end;
                }
                _ => out.push((start..end, SharedString::new_static(family))),
            }
        }
        from = to;
    }
    out
}

/// The byte ranges of `text`, read as `kind`, to draw in an emoji face,
/// under the recorded setting on this platform.
pub(crate) fn overrides(text: &str, kind: TextKind) -> Vec<(Range<usize>, SharedString)> {
    overrides_with(text, kind, style(), platform())
}

/// `base` face overrides with `emoji` ones laid over them: inside an emoji
/// range the emoji face wins, and what is left of a base range outside
/// every emoji range keeps its face. Both lists are in order and apart;
/// so is the answer, as GPUI's overrides need.
pub(crate) fn merge(
    base: &[(Range<usize>, SharedString)],
    emoji: &[(Range<usize>, SharedString)],
) -> Vec<(Range<usize>, SharedString)> {
    let mut out: Vec<(Range<usize>, SharedString)> = emoji.to_vec();
    for (range, family) in base {
        let mut at = range.start;
        for (cut, _) in emoji
            .iter()
            .filter(|(cut, _)| cut.start < range.end && range.start < cut.end)
        {
            if at < cut.start {
                out.push((at..cut.start, family.clone()));
            }
            at = at.max(cut.end);
        }
        if at < range.end {
            out.push((at..range.end, family.clone()));
        }
    }
    out.sort_by_key(|(range, _)| range.start);
    out
}

/// `highlights` cut wherever a highlight or an override starts or ends, so
/// that every run GPUI makes of them lies wholly inside or outside each
/// override, which its overrides need: a run is given an override's face
/// only when the run lies within it. Parts no highlight covers are given
/// the default style. The highlights are in order and apart.
pub(crate) fn partition(
    len: usize,
    highlights: &[(Range<usize>, HighlightStyle)],
    overrides: &[(Range<usize>, SharedString)],
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut cuts: Vec<usize> = highlights
        .iter()
        .map(|(range, _)| range)
        .chain(overrides.iter().map(|(range, _)| range))
        .flat_map(|range| [range.start, range.end])
        .chain([0, len])
        .filter(|at| *at <= len)
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2)
        .filter_map(|pair| {
            let part = pair.first().copied()?..pair.get(1).copied()?;
            let style = highlights
                .iter()
                .find(|(range, _)| range.start <= part.start && part.end <= range.end)
                .map_or_else(HighlightStyle::default, |(_, style)| *style);
            Some((part, style))
        })
        .collect()
}

/// Whether the platform's text system drops tag characters before it looks
/// for a sequence's glyph, as DirectWrite does (B166).
const DROPS_TAGS: bool = cfg!(windows);

/// The flags spelled as a black flag and tag characters, England's,
/// Scotland's and Wales's, each with the private code point the bundled
/// faces draw it from too (`scripts/fit-emoji-font.py`).
pub(crate) const TAG_FLAGS: [(&str, char); 3] = [
    (
        "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}",
        '\u{f0001}',
    ),
    (
        "\u{1f3f4}\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}",
        '\u{f0002}',
    ),
    (
        "\u{1f3f4}\u{e0067}\u{e0062}\u{e0077}\u{e006c}\u{e0073}\u{e007f}",
        '\u{f0003}',
    ),
];

/// `text` with each flag spelled in tags, where one of `emoji` draws it in
/// a bundled face, replaced by its private code point and zero-width
/// joiners up to the length it had, so that every byte offset into the text
/// still holds. `None` where there is no such flag.
fn without_tags(text: &str, emoji: &[(Range<usize>, SharedString)]) -> Option<String> {
    let mut out: Option<String> = None;
    for (range, family) in emoji {
        if !EMOJI_FAMILIES.contains(&family.as_str()) {
            continue;
        }
        for (flag, private) in TAG_FLAGS {
            let Some(part) = text.get(range.clone()) else {
                continue;
            };
            for (at, _) in part.match_indices(flag) {
                let at = range.start + at;
                let mut drawn = String::from(private);
                while drawn.len() < flag.len() {
                    drawn.push('\u{200d}');
                }
                out.get_or_insert_with(|| text.to_owned())
                    .replace_range(at..at + flag.len(), &drawn);
            }
        }
    }
    out
}

/// `text` with nothing that is drawn in colours of its own inside `covered`,
/// for a text whose colour hides it: each character of an emoji there is one
/// of as many bytes that has no colour, so that every byte offset into the
/// text still holds. Beside it are the places of those that take the
/// [`BLANK`](crate::assets::BLANK) face.
pub(crate) fn without_colour(text: &str, covered: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    let mut out = String::with_capacity(text.len());
    let mut blanks = Vec::new();
    for (at, c) in text.char_indices() {
        // `U+FE0F` and `U+20E3` make an emoji of a digit too.
        let coloured = !c.is_ascii() && is_emoji(c) || matches!(c, '\u{fe0f}' | '\u{20e3}');
        if !coloured || !covered.iter().any(|range| range.contains(&at)) {
            out.push(c);
            continue;
        }
        match c.len_utf8() {
            4 => {
                blanks.push(at..at + 4);
                out.push_str(PLACE);
            }
            3 => out.push('\u{2014}'),
            _ => out.push('\u{a7}'),
        }
    }
    (out, blanks)
}

/// `text` with `highlights` and face `overrides`, its emoji drawn in the
/// emoji face the setting chooses (D133). Without emoji it is the text as
/// GPUI would draw it from the highlights and overrides alone.
pub(crate) fn styled(
    text: SharedString,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    overrides: Vec<(Range<usize>, SharedString)>,
) -> StyledText {
    styled_as(text, TextKind::Prose, highlights, overrides)
}

/// [`styled`] for a text read as `kind`.
fn styled_as(
    text: SharedString,
    kind: TextKind,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    overrides: Vec<(Range<usize>, SharedString)>,
) -> StyledText {
    #[cfg(test)]
    drawn::note(&text);
    let emoji = self::overrides(&text, kind);
    #[cfg(test)]
    drawn::masks_hold(&highlights, &emoji);
    if emoji.is_empty() && overrides.is_empty() {
        return StyledText::new(text).with_highlights(highlights);
    }
    let text = DROPS_TAGS
        .then(|| without_tags(&text, &emoji))
        .flatten()
        .map_or(text, SharedString::from);
    let overrides = if emoji.is_empty() {
        overrides
    } else {
        merge(&overrides, &emoji)
    };
    let highlights = partition(text.len(), &highlights, &overrides);
    StyledText::new(text)
        .with_highlights(highlights)
        .with_font_family_overrides(overrides)
}

/// `text` as it is, its emoji drawn in the emoji face the setting chooses.
pub(crate) fn text(text: impl Into<SharedString>) -> StyledText {
    styled(text.into(), Vec::new(), Vec::new())
}

/// A reaction key, its emoji drawn in the emoji face the setting chooses.
/// A cluster led by an `Emoji=Yes` character outside ASCII is emoji even
/// without `U+FE0F` (D133's reaction keys, Q411, EP-8).
pub(crate) fn reaction_key(key: impl Into<SharedString>) -> StyledText {
    styled_as(key.into(), TextKind::ReactionKey, Vec::new(), Vec::new())
}

/// The texts drawn through this module, for the view tests that check a
/// text is: one that is not has its emoji in whatever face the system
/// falls back to, which only a look at the screen would show (B94).
#[cfg(test)]
pub(crate) mod drawn {
    use std::cell::RefCell;
    use std::collections::BTreeSet;
    use std::ops::Range;

    use gpui::{HighlightStyle, SharedString};

    thread_local! {
        static DRAWN: RefCell<BTreeSet<String>> = const { RefCell::new(BTreeSet::new()) };
    }

    pub(super) fn note(text: &str) {
        DRAWN.with_borrow_mut(|drawn| drawn.insert(text.to_owned()));
    }

    /// Fails where one of `highlights` hides its words in the colour of its
    /// background and one of the `emoji` ranges is under it: an emoji keeps
    /// its own colours there (B1069).
    pub(super) fn masks_hold(
        highlights: &[(Range<usize>, HighlightStyle)],
        emoji: &[(Range<usize>, SharedString)],
    ) {
        for (mask, style) in highlights {
            let masks = style.color.is_some() && style.color == style.background_color;
            let shows = |range: &Range<usize>| mask.start < range.end && range.start < mask.end;
            assert!(
                !masks || !emoji.iter().any(|(range, _)| shows(range)),
                "an emoji shows through a mask"
            );
        }
    }

    /// The texts drawn on this thread since the last call.
    pub(crate) fn take() -> BTreeSet<String> {
        DRAWN.take()
    }
}

pub(crate) mod faces;

#[cfg(test)]
mod presentation_tests;

#[cfg(test)]
mod tests {
    use gpui::{FontWeight, HighlightStyle, SharedString};
    use kyubi_core::emoji::{EmojiPlatform, TextKind};
    use kyubi_settings::groups::EmojiStyle;

    use super::{
        NEWER, PLACE, TAG_FLAGS, chars, from_number, merge, number, overrides_with, partition,
        without_colour, without_tags,
    };
    use crate::assets::{BLOBMOJI, NOTO, OPENMOJI, TWEMOJI};

    const WINDOWS: EmojiPlatform = EmojiPlatform {
        bundled_colour: true,
        system_flags: false,
    };
    const ELSEWHERE: EmojiPlatform = EmojiPlatform {
        bundled_colour: false,
        system_flags: true,
    };

    /// B166: a flag spelled in tags is drawn from its private code point in
    /// a bundled face, with every other byte of the text where it was, and
    /// is left alone in the platform's face.
    #[test]
    fn a_flag_spelled_in_tags_keeps_its_place() {
        for (flag, private) in TAG_FLAGS {
            let text = format!("a {flag}\u{1f389} b");
            let emoji = overrides_with(&text, TextKind::Prose, EmojiStyle::OpenMoji, WINDOWS);
            let drawn = without_tags(&text, &emoji).expect("a flag in a bundled face");
            assert_eq!(drawn.len(), text.len());
            assert_eq!(drawn.find(private), Some(2));
            assert_eq!(drawn.find('\u{1f389}'), text.find('\u{1f389}'));
            let system = overrides_with(&text, TextKind::Prose, EmojiStyle::System, ELSEWHERE);
            assert_eq!(without_tags(&text, &system), None);
        }
        let plain = "a \u{1f3f4} b";
        let emoji = overrides_with(plain, TextKind::Prose, EmojiStyle::Twemoji, WINDOWS);
        assert_eq!(without_tags(plain, &emoji), None, "a black flag stays one");
    }

    fn ranges(
        text: &str,
        style: EmojiStyle,
        platform: EmojiPlatform,
    ) -> Vec<(usize, usize, String)> {
        overrides_with(text, TextKind::Prose, style, platform)
            .into_iter()
            .map(|(range, family)| (range.start, range.end, family.to_string()))
            .collect()
    }

    fn none() -> Vec<(usize, usize, String)> {
        Vec::new()
    }

    fn system() -> String {
        super::SYSTEM.to_owned()
    }

    /// The shell's facts: the heart with its selector is one cluster of two
    /// characters, the first `Emoji=Yes` without `Emoji_Presentation`.
    #[test]
    fn the_facts_of_a_heart_and_a_flag() {
        let heart = chars("\u{2764}\u{fe0f}");
        assert_eq!(heart.len(), 2);
        assert_eq!(
            heart
                .first()
                .map(|c| (c.code, c.emoji, c.presentation, c.starts_cluster)),
            Some((0x2764, true, false, true))
        );
        assert_eq!(
            heart.get(1).map(|c| (c.code, c.starts_cluster)),
            Some((0xfe0f, false))
        );
        let flag = chars("\u{1f1ef}\u{1f1f5} ok");
        assert_eq!(
            flag.iter().map(|c| c.starts_cluster).collect::<Vec<_>>(),
            [true, false, true, true, true]
        );
        assert!(flag.first().is_some_and(|c| c.emoji && c.presentation));
        assert!(chars("a").first().is_some_and(|c| !c.emoji));
    }

    // The tests below call the core's `emoji_runs` and wait on its proof
    // (component 50): until then its body is the frozen spec's stub.

    /// D133: "I ❤️ you" draws the heart and its selector in the emoji face.
    #[test]
    fn a_heart_with_its_selector_is_emoji() {
        assert_eq!(
            ranges("I \u{2764}\u{fe0f} you", EmojiStyle::System, ELSEWHERE),
            [(2, 8, system())]
        );
        assert_eq!(
            ranges("I \u{2764}\u{fe0f} you", EmojiStyle::Twemoji, WINDOWS),
            [(2, 8, "Twemoji".to_owned())]
        );
        assert_eq!(
            ranges("I \u{2764}\u{fe0f} you", EmojiStyle::OpenMoji, WINDOWS),
            [(2, 8, "OpenMoji".to_owned())]
        );
        // Where no bundled face is drawn in colour, the setting draws as
        // `system`.
        assert_eq!(
            ranges("I \u{2764}\u{fe0f} you", EmojiStyle::Twemoji, ELSEWHERE),
            [(2, 8, system())]
        );
    }

    /// D133: a bare heart has text presentation and keeps the text face.
    #[test]
    fn a_bare_heart_is_text() {
        assert_eq!(ranges("\u{2764}", EmojiStyle::System, WINDOWS), none());
        assert_eq!(ranges("\u{2764}", EmojiStyle::Twemoji, WINDOWS), none());
    }

    /// D133's reaction keys (Q411, answered 2026-12-21): a bare heart as a
    /// key is emoji, while `1` as a key and a heart with `U+FE0E` stay text.
    #[test]
    fn a_bare_heart_as_a_reaction_key_is_emoji() {
        let key = |text: &str| -> Vec<(usize, usize, String)> {
            overrides_with(text, TextKind::ReactionKey, EmojiStyle::System, WINDOWS)
                .into_iter()
                .map(|(range, family)| (range.start, range.end, family.to_string()))
                .collect()
        };
        assert_eq!(key("\u{2764}"), [(0, 3, system())]);
        assert_eq!(key("1"), none());
        assert_eq!(key("\u{2764}\u{fe0e}"), none());
    }

    /// D133: a flag under `system` is drawn in Twemoji where the platform's
    /// face has none, and in the platform's face where it has them.
    #[test]
    fn a_flag_takes_twemoji_where_the_platform_has_none() {
        assert_eq!(
            ranges("\u{1f1ef}\u{1f1f5} ok", EmojiStyle::System, WINDOWS),
            [(0, 8, "Twemoji".to_owned())]
        );
        assert_eq!(
            ranges("\u{1f1ef}\u{1f1f5} ok", EmojiStyle::System, ELSEWHERE),
            [(0, 8, system())]
        );
        assert_eq!(
            ranges("\u{1f1ef}\u{1f1f5} ok", EmojiStyle::OpenMoji, WINDOWS),
            [(0, 8, "OpenMoji".to_owned())]
        );
    }

    /// D212: a character newer than `unicode-properties` knows is emoji,
    /// alone and with a skin tone, and takes the chosen face.
    #[test]
    fn the_newest_emoji_are_emoji() {
        for c in NEWER {
            let text = format!("a {c}\u{1f3fd}");
            assert_eq!(
                ranges(&text, EmojiStyle::Noto, WINDOWS),
                [(2, 10, NOTO.to_owned())],
                "U+{:04X}",
                u32::from(c)
            );
        }
    }

    /// D212: each setting's emoji are drawn in its own face where bundled
    /// faces are in colour, flags too, and the setting is read back as it
    /// was recorded.
    #[test]
    fn each_setting_has_its_face() {
        for (style, face) in [
            (EmojiStyle::Twemoji, TWEMOJI),
            (EmojiStyle::OpenMoji, OPENMOJI),
            (EmojiStyle::Noto, NOTO),
            (EmojiStyle::Blobmoji, BLOBMOJI),
        ] {
            for text in ["\u{1f1ef}\u{1f1f5}", "\u{2764}\u{fe0f}"] {
                let end = text.len();
                assert_eq!(ranges(text, style, WINDOWS), [(0, end, face.to_owned())]);
                assert_eq!(ranges(text, style, ELSEWHERE), [(0, end, system())]);
            }
        }
        for style in [
            EmojiStyle::System,
            EmojiStyle::Twemoji,
            EmojiStyle::OpenMoji,
            EmojiStyle::Noto,
            EmojiStyle::Blobmoji,
        ] {
            assert_eq!(from_number(number(style)), style);
        }
    }

    /// Plain text, ASCII or not, has no override.
    #[test]
    fn plain_text_has_none() {
        assert_eq!(ranges("hello", EmojiStyle::Twemoji, WINDOWS), none());
        assert_eq!(
            ranges("r\u{e9}sum\u{e9} \u{43e}", EmojiStyle::Twemoji, WINDOWS),
            none()
        );
        assert_eq!(ranges("1 # *", EmojiStyle::Twemoji, WINDOWS), none());
    }

    /// A code span's face gives way to the emoji inside it, and keeps the
    /// rest of its range on both sides.
    #[test]
    fn an_emoji_inside_a_code_span_takes_the_emoji_face() {
        let mono = SharedString::new_static("Source Code Pro");
        let emoji = SharedString::new_static("Twemoji");
        let merged = merge(&[(0..10, mono.clone())], &[(4..8, emoji.clone())]);
        assert_eq!(merged, [(0..4, mono.clone()), (4..8, emoji), (8..10, mono)]);
    }

    /// Ranges apart from each other pass through merged, in order.
    #[test]
    fn ranges_apart_pass_through_in_order() {
        let mono = SharedString::new_static("Source Code Pro");
        let emoji = SharedString::new_static("Twemoji");
        let merged = merge(&[(10..12, mono.clone())], &[(0..4, emoji.clone())]);
        assert_eq!(merged, [(0..4, emoji), (10..12, mono)]);
    }

    /// Nothing inside a covered stretch is drawn in an emoji face, whatever
    /// makes it an emoji, and no byte offset moves (B1069).
    #[test]
    fn nothing_covered_keeps_its_colours() {
        let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
        let england = TAG_FLAGS[0].0;
        for emoji in [
            "\u{1f98a}",
            "\u{2764}\u{fe0f}",
            "\u{2764}",
            "\u{a9}\u{fe0f}",
            "1\u{fe0f}\u{20e3}",
            "\u{1f1ef}\u{1f1f5}",
            "\u{1f44b}\u{1f3fd}",
            family,
            england,
            "\u{1f6d8}",
        ] {
            let text = format!("a {emoji} b {emoji}");
            let covered = 2..2 + emoji.len();
            let (drawn, blanks) = without_colour(&text, std::slice::from_ref(&covered));
            assert_eq!(drawn.len(), text.len());
            assert_eq!(drawn.get(covered.end..), text.get(covered.end..));
            assert!(blanks.iter().all(|r| drawn.get(r.clone()) == Some(PLACE)));
            for kind in [TextKind::Prose, TextKind::ReactionKey] {
                let faces = overrides_with(&drawn, kind, EmojiStyle::Twemoji, WINDOWS);
                assert!(
                    faces.iter().all(|(range, _)| range.start >= covered.end),
                    "{emoji:?}: {faces:?}"
                );
            }
        }
    }

    /// The highlights are cut at each override's edges, keep their styles
    /// inside, and the parts between them take the default style.
    #[test]
    fn highlights_are_cut_at_the_overrides() {
        let bold = HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            ..HighlightStyle::default()
        };
        let emoji = SharedString::new_static("Twemoji");
        let parts = partition(12, &[(0..8, bold)], &[(2..6, emoji)]);
        assert_eq!(
            parts,
            [
                (0..2, bold),
                (2..6, bold),
                (6..8, bold),
                (8..12, HighlightStyle::default()),
            ]
        );
    }
}
