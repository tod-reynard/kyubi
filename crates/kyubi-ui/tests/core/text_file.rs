// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The independent test of `kyubi_core::text_file` (component 124 of
//! verification.md, TF-1 to TF-21), written by neither Verus role (D77) from
//! D570, D571 and the prose of the properties, without reading the
//! specification functions. Each rule stands here a second time, the way the
//! prose says it, with the standard library and Unicode's own tables.

use kyubi_core::media_limits::MediaLimits;
use kyubi_core::received::{MessageFile, Opens, message_opens};
use kyubi_core::rich_text::Limits;
use kyubi_core::text_file::{
    CharShown, MarkdownView, SentText, TextClaim, TextCode, TextFetch, TextRow, char_name,
    char_shown, line_highlighted, markdown_view, reads_as_text, text_card, text_claim, text_code,
    text_fetch, text_kept, text_rows,
};
use proptest::prelude::*;
use std::collections::BTreeSet;
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use syntect::parsing::Regex;

const MARKDOWN: &str = "md markdown mdown mkd";
const TEXT: &str = "txt text log csv tsv json jsonl ndjson jsonc json5 yaml yml toml ini cfg \
    conf env properties lock \
    xml html htm svg css scss less vue tex rst adoc org srt vtt ics vcf diff patch graphql proto \
    js mjs cjs ts tsx jsx rs go c h cc cpp hpp cs java kt swift gradle \
    py rb php pl lua r sh bash zsh fish nu ps1 bat cmd sql cmake nix";
const WHOLE_NAMES: &str = "makefile dockerfile readme license changelog";
const APPLICATION: &str = "json x-ndjson xml toml yaml x-yaml javascript x-sh sql";

/// Whether `word` is one of `list`, in any ASCII case.
fn on(list: &str, word: &str) -> bool {
    list.split_whitespace()
        .any(|entry| entry.eq_ignore_ascii_case(word))
}

/// TF-1 to TF-4 as the prose has them.
fn claim(name: &str, declared: &str) -> TextClaim {
    let by_name = match name.rsplit_once('.') {
        Some((_, extension)) if on(MARKDOWN, extension) => TextClaim::Markdown,
        Some((_, extension)) if on(TEXT, extension) => TextClaim::Text,
        None if on(WHOLE_NAMES, name) => TextClaim::Text,
        _ => TextClaim::Nothing,
    };
    if by_name != TextClaim::Nothing {
        return by_name;
    }
    let kind = declared.split(';').next().unwrap_or("");
    let kind = kind.trim_matches(' ').to_ascii_lowercase();
    match kind.split_once('/') {
        Some(("text", "markdown" | "x-markdown")) => TextClaim::Markdown,
        Some(("text", _)) => TextClaim::Text,
        Some(("application", rest)) if on(APPLICATION, rest) => TextClaim::Text,
        Some(("image", "svg+xml")) => TextClaim::Text,
        _ => TextClaim::Nothing,
    }
}

#[test]
fn tf1_to_tf4_a_name_claims_before_a_type() {
    assert_eq!(MARKDOWN.split_whitespace().count(), 4);
    assert_eq!(TEXT.split_whitespace().count(), 74);
    let mut names: Vec<String> = Vec::new();
    let others = "exe png zip pdf docx mp4 gitignore bin";
    for word in [MARKDOWN, TEXT, WHOLE_NAMES, others]
        .into_iter()
        .flat_map(str::split_whitespace)
    {
        for word in [word.to_owned(), word.to_ascii_uppercase()] {
            for stem in ["", ".", "notes.", "a.tar.", "a..", "名前.", "txt.zip."] {
                for end in ["", " ", ".", "x", "é"] {
                    names.push(format!("{stem}{word}{end}"));
                }
            }
            names.push(format!("folder/{word}"));
        }
    }
    names.extend(["", ".", "..", "K.md", "a.\u{212a}t"].map(str::to_owned));

    let mut types: Vec<String> = vec![String::new(), ";".into(), "text".into(), "/".into()];
    let applications = APPLICATION
        .split_whitespace()
        .map(|kind| format!("application/{kind}"));
    let kinds = [
        "text/markdown",
        "text/x-markdown",
        "text/plain",
        "text/",
        "image/svg+xml",
        "image/png",
        "application/octet-stream",
        "application/",
        "application/jsonx",
        "textual/plain",
    ];
    for kind in applications.chain(kinds.map(str::to_owned)) {
        types.push(kind.to_ascii_uppercase());
        types.push(format!("  {kind} ; charset=utf-8"));
        types.push(format!("{kind};text/markdown"));
        types.push(format!("\t{kind}"));
        types.push(format!("x{kind}"));
        types.push(kind);
    }
    for name in &names {
        for declared in &types {
            assert_eq!(
                text_claim(name, declared),
                claim(name, declared),
                "{name:?}, {declared:?}"
            );
        }
    }
    // A few, so that the reference is not the only thing that says it.
    assert_eq!(text_claim("README.md", ""), TextClaim::Markdown);
    assert_eq!(text_claim("main.rs", "image/png"), TextClaim::Text);
    assert_eq!(text_claim("photo.png", "image/png"), TextClaim::Nothing);
    assert_eq!(text_claim("photo.png", "text/plain"), TextClaim::Text);
    assert_eq!(text_claim("txt", ""), TextClaim::Nothing);
    assert_eq!(text_claim(".env", ""), TextClaim::Text);
    assert_eq!(text_claim("Makefile", ""), TextClaim::Text);
}

#[test]
fn tf5_to_tf9_what_is_fetched_and_kept() {
    const PREVIEW: u64 = 262_144;
    const VIEW: u64 = 4_194_304;
    let lengths = [
        0,
        1,
        PREVIEW - 1,
        PREVIEW,
        PREVIEW + 1,
        VIEW - 1,
        VIEW,
        VIEW + 1,
        u64::MAX,
    ];
    let flags = [false, true];
    for (claimed, refused, pending, opened) in flags.into_iter().flat_map(|a| {
        flags.into_iter().flat_map(move |b| {
            flags
                .into_iter()
                .flat_map(move |c| flags.map(move |d| (a, b, c, d)))
        })
    }) {
        for size in lengths.map(Some).into_iter().chain([None]) {
            let expected = if !claimed || refused {
                TextFetch::NotText
            } else if pending {
                TextFetch::Stored
            } else if size.is_some_and(|size| size > VIEW) {
                TextFetch::TooLarge
            } else if opened || size.is_some_and(|size| size <= PREVIEW) {
                TextFetch::Fetch
            } else {
                TextFetch::NotLoaded
            };
            let file = SentText {
                claimed,
                refused,
                pending,
                size,
                opened,
            };
            assert_eq!(
                text_fetch(&file, &MediaLimits::defaults()),
                expected,
                "{size:?}, opened {opened}"
            );
        }
        for body in lengths {
            let kept = text_kept(body, opened, &MediaLimits::defaults());
            assert_eq!(kept, body <= if opened { VIEW } else { PREVIEW });
            // A body that was refused gives no second request.
            let again = SentText {
                claimed: true,
                refused: false,
                pending: false,
                size: Some(body),
                opened,
            };
            assert_eq!(
                text_fetch(&again, &MediaLimits::defaults()) == TextFetch::Fetch,
                kept
            );
        }
    }
}

#[test]
fn tf10_the_mark_names_the_encoding() {
    const BYTES: [u8; 7] = [0xEF, 0xBB, 0xBF, 0xFE, 0xFF, 0x00, 0x61];
    let mut beginnings: Vec<Vec<u8>> = vec![Vec::new()];
    let mut from = 0;
    for _ in 0..4 {
        let to = beginnings.len();
        for at in from..to {
            for byte in BYTES {
                let mut longer = beginnings[at].clone();
                longer.push(byte);
                beginnings.push(longer);
            }
        }
        from = to;
    }
    assert_eq!(beginnings.len(), 1 + 7 + 49 + 343 + 2401);
    for bytes in beginnings {
        let expected = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            (TextCode::Utf8, 3)
        } else if bytes.starts_with(&[0xFF, 0xFE]) {
            (TextCode::Utf16Le, 2)
        } else if bytes.starts_with(&[0xFE, 0xFF]) {
            (TextCode::Utf16Be, 2)
        } else {
            (TextCode::Utf8, 0)
        };
        assert_eq!(text_code(&bytes), expected, "{bytes:?}");
    }
}

/// The characters that have `property`, by Unicode's tables as `regex` has
/// them, which kyubi has by way of syntect.
fn having(property: &str) -> BTreeSet<char> {
    let class = Regex::new(format!(r"\p{{{property}}}"));
    let mut buffer = [0; 4];
    ('\0'..=char::MAX)
        .filter(|c| class.is_match(c.encode_utf8(&mut buffer)))
        .collect()
}

fn joiner(c: char) -> bool {
    matches!(c, '\u{200C}' | '\u{200D}')
}

/// TF-12 as the prose has it.
struct Named {
    always: BTreeSet<char>,
    selectors: BTreeSet<char>,
}

/// Read once: a search through every character takes a second.
static NAMED: LazyLock<Named> = LazyLock::new(Named::new);

impl Named {
    fn new() -> Self {
        let selectors = having("Variation_Selector");
        let mut always = having("Default_Ignorable_Code_Point");
        always.retain(|c| !joiner(*c) && !selectors.contains(c));
        let bidi = having("Bidi_Control");
        assert_eq!(bidi.len(), 12);
        always.extend(bidi);
        always.extend(('\0'..='\u{9F}').filter(|c| c.is_control()));
        always.extend(['\u{FFF9}', '\u{FFFA}', '\u{FFFB}', '\u{2028}', '\u{2029}']);
        for shown in ['\t', '\n', '\r'] {
            always.remove(&shown);
        }
        Self { always, selectors }
    }

    fn shown(&self, c: char, before: Option<char>) -> CharShown {
        if c == '\t' {
            return CharShown::Tab;
        }
        let selector = self.selectors.contains(&c);
        let itself = if joiner(c) {
            before.is_some_and(|b| b >= '\u{600}' && !joiner(b))
        } else if selector {
            before.is_some_and(|b| {
                (b >= '\u{80}' && !self.selectors.contains(&b) && !joiner(b))
                    || (c == '\u{FE0F}' && (b.is_ascii_digit() || b == '#' || b == '*'))
            })
        } else {
            !self.always.contains(&c)
        };
        if itself {
            CharShown::Itself
        } else {
            CharShown::Named
        }
    }
}

#[test]
fn tf12_what_cannot_be_seen_is_named() {
    let befores = [
        None,
        Some('a'),
        Some('7'),
        Some('#'),
        Some('\u{7F}'),
        Some('\u{80}'),
        Some('\u{5FF}'),
        Some('\u{600}'),
        Some('\u{FE0F}'),
        Some('\u{180B}'),
        Some('\u{200C}'),
        Some('\u{200D}'),
        Some('ی'),
        Some('漢'),
        Some('👩'),
        Some('\u{202E}'),
    ];
    for c in '\0'..=char::MAX {
        for before in befores {
            assert_eq!(
                char_shown(c, before),
                NAMED.shown(c, before),
                "{:X} after {before:?}",
                u32::from(c)
            );
        }
    }
    // What stands before counts for joiners and selectors alone, and for them
    // it is asked of every character.
    for before in '\0'..=char::MAX {
        for c in ['\u{200C}', '\u{200D}', '\u{FE00}', '\u{FE0F}', '\u{E0100}'] {
            assert_eq!(char_shown(c, Some(before)), NAMED.shown(c, Some(before)));
        }
    }
}

/// How many characters of `text` are named.
fn named_in(text: &str) -> usize {
    let mut before = None;
    text.chars()
        .filter(|c| char_shown(*c, before.replace(*c)) == CharShown::Named)
        .count()
}

#[test]
fn tf12_languages_stay_whole_and_hidden_runs_are_seen() {
    for whole in [
        "می\u{200C}خواهم",
        "👩\u{200D}👩\u{200D}👧\u{200D}👦",
        "❤\u{FE0F}\u{200D}🔥",
        "1\u{FE0F}\u{20E3} #\u{FE0F}\u{20E3}",
        "葛\u{E0100}城",
        "Tiếng Việt, naïve, Ελλάδα, עברית, العربية",
    ] {
        assert_eq!(named_in(whole), 0, "{whole:?}");
    }
    assert_eq!(named_in("ad\u{200D}min"), 1);
    assert_eq!(named_in("a\u{202E}b\u{2066}c"), 2);
    let hidden: String = "secret"
        .bytes()
        .filter_map(|byte| char::from_u32(0xE0100 + u32::from(byte)))
        .collect();
    assert_eq!(named_in(&format!("a{hidden}")), 6);
    assert_eq!(named_in(&format!("😀{hidden}")), 5);
    assert_eq!(named_in(&format!("漢{}", "\u{200C}".repeat(40))), 39);
}

#[test]
fn tf19_a_name_is_the_code_point() {
    for c in '\0'..=char::MAX {
        assert_eq!(char_name(c), format!("[U+{:04X}]", u32::from(c)));
    }
}

/// The characters TF-14 gives two cells.
fn wide(c: char) -> bool {
    matches!(u32::from(c),
        0x0900..=0x115F | 0x2329..=0x232A | 0x2E80..=0x303E | 0x3041..=0xA4CF
        | 0xA960..=0xA97F | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFDFD
        | 0xFE30..=0xFE6F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F000..=0x1FAFF
        | 0x20000..=0x3FFFD
        | 0x231A..=0x231B | 0x23E9..=0x23EC | 0x23F0 | 0x23F3 | 0x25FD..=0x25FE
        | 0x2600..=0x27BF | 0x2B1B..=0x2B1C | 0x2B50 | 0x2B55)
}

/// The lines of `text` by TF-13, as where each begins and ends.
fn lines(text: &[char]) -> Vec<(usize, usize)> {
    let mut lines = Vec::new();
    let mut from = 0;
    let mut at = 0;
    while at < text.len() {
        let end = match (text[at], text.get(at + 1)) {
            ('\r', Some('\n')) => 2,
            ('\r' | '\n', _) => 1,
            _ => 0,
        };
        if end > 0 {
            lines.push((from, at));
            from = at + end;
        }
        at += end.max(1);
    }
    if from < text.len() {
        lines.push((from, text.len()));
    }
    lines
}

/// TF-13 to TF-16 as the prose has them: each line wrapped by itself.
fn wrapped(text: &[char], cells: usize) -> Vec<TextRow> {
    let cells = cells.max(1);
    let blank = |c: char| c == ' ' || c == '\t';
    let mut rows = Vec::new();
    for (index, (begin, end)) in lines(text).into_iter().enumerate() {
        let mut from = begin;
        loop {
            // As many characters as fit, and at least one.
            let mut to = from;
            let mut used = 0_usize;
            while to < end {
                let c = text[to];
                let before = (to > begin).then(|| text[to - 1]);
                let after = match NAMED.shown(c, before) {
                    CharShown::Tab => (used / 4 + 1) * 4,
                    CharShown::Named => used + char_name(c).len(),
                    CharShown::Itself if joiner(c) || NAMED.selectors.contains(&c) => used,
                    CharShown::Itself => used + if wide(c) { 2 } else { 1 },
                };
                if after > cells && to > from {
                    break;
                }
                used = after;
                to += 1;
            }
            if to < end {
                if blank(text[to]) {
                    to += 1;
                } else if let Some(last) = (from..to).rev().find(|at| blank(text[*at])) {
                    to = last + 1;
                }
            }
            rows.push(TextRow {
                from,
                to,
                line: index + 1,
                first: from == begin,
            });
            from = to;
            if from >= end {
                break;
            }
        }
    }
    rows
}

/// A row as numbers, which can be compared and printed.
fn plain(rows: &[TextRow]) -> Vec<(usize, usize, usize, bool)> {
    rows.iter()
        .map(|row| (row.from, row.to, row.line, row.first))
        .collect()
}

/// A letter, both blanks, both line ends, a wide and a named character, a
/// joiner and a selector.
const KINDS: [char; 9] = [
    'a', ' ', '\t', '\n', '\r', '漢', '\u{202E}', '\u{200D}', '\u{FE0F}',
];

#[test]
fn tf13_to_tf16_every_short_text_wraps_as_the_reference() {
    for length in 0..=6_u32 {
        // Every window for the shorter texts; the longest go through the
        // narrow ones, where six characters make the most rows.
        let windows: &[usize] = if length < 6 {
            &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, usize::MAX]
        } else {
            &[1, 3, 5]
        };
        for number in 0..KINDS.len().pow(length) {
            let mut rest = number;
            let text: Vec<char> = (0..length)
                .map(|_| {
                    let c = KINDS[rest % KINDS.len()];
                    rest /= KINDS.len();
                    c
                })
                .collect();
            for cells in windows {
                assert_eq!(
                    plain(&text_rows(&text, *cells)),
                    plain(&wrapped(&text, *cells)),
                    "{text:?} in {cells}"
                );
            }
        }
    }
}

#[test]
fn tf15_the_examples_of_the_prose() {
    let rows = |text: &str| {
        let text: Vec<char> = text.chars().collect();
        text_rows(&text, 5)
            .iter()
            .map(|row| text[row.from..row.to].iter().collect::<String>())
            .collect::<Vec<_>>()
    };
    assert_eq!(rows("abcde fghij"), ["abcde ", "fghij"]);
    assert_eq!(rows("ab cd ef"), ["ab cd ", "ef"]);
    assert_eq!(rows("a\r\n\r\nb\n"), ["a", "", "b"]);
    assert_eq!(rows(""), [""; 0]);
}

fn any_text() -> impl Strategy<Value = Vec<char>> {
    let one = prop_oneof![
        6 => proptest::char::range('a', 'z'),
        3 => proptest::sample::select(KINDS.to_vec()),
        1 => any::<char>(),
    ];
    proptest::collection::vec(one, 0..400)
}

proptest! {
    #[test]
    fn tf13_to_tf16_longer_texts_wrap_as_the_reference(text in any_text(), cells in 0_usize..90) {
            prop_assert_eq!(
            plain(&text_rows(&text, cells)),
            plain(&wrapped(&text, cells))
        );
    }

    #[test]
    fn tf11_a_nul_makes_it_no_text(mut text in any_text(), at in any::<prop::sample::Index>()) {
        prop_assert_eq!(reads_as_text(&text), !text.contains(&'\0'));
        let at = at.index(text.len() + 1);
        text.insert(at, '\0');
        prop_assert!(!reads_as_text(&text));
    }

    #[test]
    fn tf18_the_card_has_the_first_ten_lines(
        lengths in proptest::collection::vec(prop_oneof![Just(0_usize), 1..9_usize, 198..203_usize], 0..14),
        end in proptest::sample::select(vec!["\n", "\r\n", "\r"]),
        closed in any::<bool>(),
    ) {
        let mut text: String = lengths
            .iter()
            .map(|length| "é".repeat(*length))
            .collect::<Vec<_>>()
            .join(end);
        if closed {
            text.push_str(end);
        }
        let text: Vec<char> = text.chars().collect();
        let expected: Vec<_> = lines(&text)
            .into_iter()
            .take(10)
            .enumerate()
            .map(|(index, (from, to))| (from, to.min(from + 200), index + 1, true))
            .collect();
        prop_assert_eq!(plain(&text_card(&text)), expected);
    }
}

#[test]
fn tf20_and_tf21_bounds_at_their_edges() {
    let near = |bound: usize| [0, bound - 1, bound, bound + 1, usize::MAX];
    for bytes in near(262_144) {
        for depth in near(64) {
            for raw in near(2_000) {
                let view = markdown_view(bytes, depth, raw);
                assert!(
                    match view {
                        MarkdownView::TooLarge => bytes > 262_144,
                        MarkdownView::TooDeep => bytes <= 262_144 && depth > 64,
                        MarkdownView::TooMuchHtml => bytes <= 262_144 && depth <= 64 && raw > 2_000,
                        MarkdownView::Rendered => bytes <= 262_144 && depth <= 64 && raw <= 2_000,
                    },
                    "{bytes}, {depth}, {raw}"
                );
            }
        }
    }
    for line in near(2_000) {
        for before in near(1_048_576)
            .into_iter()
            .chain([1_046_575, 1_046_576, 1_046_577])
        {
            let expected = line <= 2_000 && before as u128 + line as u128 <= 1_048_576;
            assert_eq!(line_highlighted(before, line), expected, "{before}, {line}");
        }
    }
}

#[test]
fn d571_a_document_has_the_depth_of_a_message_and_more_room() {
    let document = Limits::document();
    assert_eq!(document.max_depth, Limits::standard().max_depth);
    assert_eq!(document.max_spans, 65_536);
    assert_eq!(document.max_text, 1 << 20);
}

/// RF-7 for a text file: the viewer, before any link of the message.
#[test]
fn rf7_a_text_file_opens_in_the_viewer() {
    for links in [false, true] {
        assert_eq!(message_opens(MessageFile::Text, links), Opens::Viewer);
    }
}

/// The largest file the viewer reads, in the shapes that would cost most if a
/// row were looked for from the text's beginning or a break from the line's.
/// A linear pass takes about a second in a development build, and one that
/// grows with the square of the text hours, so the bound can be generous.
#[test]
fn tf17_the_worst_texts_end_in_time() {
    const LARGEST: usize = 4 << 20;
    let shapes: [&[char]; 6] = [
        &['a'],
        &['\n'],
        &[' '],
        &['\t'],
        &['a', '\u{200D}', '\u{FE0F}'],
        &[' ', 'w', 'w', 'w', 'w', 'w', 'w', 'w', 'w', 'w', 'w', 'w'],
    ];
    for shape in shapes {
        let text: Vec<char> = shape.iter().copied().cycle().take(LARGEST).collect();
        for cells in [1, 10, usize::MAX] {
            let began = Instant::now();
            let rows = text_rows(&text, cells);
            assert!(!rows.is_empty() && rows.len() <= LARGEST);
            assert!(
                began.elapsed() < Duration::from_secs(60),
                "{shape:?}, {cells}"
            );
        }
        assert!(text_card(&text).len() <= 10);
        assert!(reads_as_text(&text));
    }
}
