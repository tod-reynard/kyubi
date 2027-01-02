// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! App links (`kyubi://settings/<key>`, D710) against a reference written
//! from D710 and the readings in verification.md, 141, with the standard
//! library's text functions and without the module's specification
//! functions (D77): what one is and what it opens, where one stands in a
//! typed text, and what the sanitizer makes of one as an `a`'s target.

use kyubi_core::app_link::{AppLink, app_links, parse, setting_link};
use kyubi_core::message_text::{Address, addresses};
use kyubi_core::rich_text::{Kind, Limits, Rgb, RichToken, Theme, sanitize};
use kyubi_matrix::html::tokens;
use kyubi_matrix::typed_links::typed_links;
use proptest::prelude::*;

/// What a text opens, by the reference: a setting's key, or an unknown
/// thing.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Opens {
    Setting(String),
    Unknown,
}

const SCHEME: &str = "kyubi://";

fn is_rest(c: char) -> bool {
    c.is_ascii_alphanumeric() || "._~%/?=&+-".contains(c)
}

fn is_key(rest: &str) -> bool {
    rest.len() <= 128
        && rest.split('.').all(|piece| {
            !piece.is_empty()
                && piece
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        })
}

/// D710's *The form* and *One kind exists*.
fn reference(text: &str) -> Option<Opens> {
    let scheme = text.get(..SCHEME.len())?;
    if text.len() > 1024 || !scheme.eq_ignore_ascii_case(SCHEME) {
        return None;
    }
    let (kind, rest) = text.get(SCHEME.len()..)?.split_once('/')?;
    let kind_fits = (1..=32).contains(&kind.len())
        && kind
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !kind_fits || rest.is_empty() || !rest.chars().all(is_rest) {
        return None;
    }
    Some(if kind == "settings" && is_key(rest) {
        Opens::Setting(rest.to_owned())
    } else {
        Opens::Unknown
    })
}

fn read(text: &str) -> Option<Opens> {
    Some(match parse(text)? {
        AppLink::Setting { key } => Opens::Setting(key.as_str().to_owned()),
        AppLink::Unknown => Opens::Unknown,
    })
}

/// The app links of `text` by the reference, in characters: at each place
/// outside `taken` where the scheme starts with no ASCII letter or digit
/// before it, the longest run of link characters up to a taken stretch,
/// less the full stops and question marks at its end.
fn typed(text: &str, taken: &[Address]) -> Vec<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let free = |i: usize| !taken.iter().any(|a| a.from <= i && i < a.to);
    let mut found: Vec<(usize, usize)> = Vec::new();
    for from in 0..chars.len() {
        let after = from + SCHEME.len();
        let Some(scheme) = chars.get(from..after) else {
            break;
        };
        let scheme: String = scheme.iter().collect();
        if !scheme.eq_ignore_ascii_case(SCHEME)
            || (from..after).any(|i| !free(i))
            || (from > 0 && chars[from - 1].is_ascii_alphanumeric())
            || found.last().is_some_and(|(_, to)| from < *to)
        {
            continue;
        }
        let run: String = chars[after..]
            .iter()
            .zip(after..)
            .take_while(|(c, i)| is_rest(**c) && free(*i))
            .map(|(c, _)| *c)
            .collect();
        let link = format!("{scheme}{}", run.trim_end_matches(['.', '?']));
        if reference(&link).is_some() {
            found.push((from, from + link.chars().count()));
        }
    }
    found
}

/// Pieces that stand in links, beside them, or nearly in one.
fn piece() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => Just("kyubi://settings/".to_owned()),
        1 => Just("KyUbI://".to_owned()),
        1 => Just("kyubi://".to_owned()),
        1 => Just("kyubi:/".to_owned()),
        1 => Just("kyub\u{456}://settings/".to_owned()),
        1 => Just("\u{212a}yubi://settings/".to_owned()),
        1 => Just("settings/".to_owned()),
        1 => Just("Settings/".to_owned()),
        1 => Just("rooms/".to_owned()),
        3 => "[a-z0-9_]{1,6}(\\.[a-z0-9_]{1,6}){0,2}",
        1 => "[A-Za-z0-9._~%/?=&+-]{1,6}",
        1 => "[ -~]{1,3}",
        1 => prop::sample::select(vec![
            "\u{202e}", "\u{200b}", "\u{a0}", "\n", "\t", "。", "部屋", "é", "(", ")", " ", "\\",
            "#", "@", ":", "\0",
        ])
        .prop_map(str::to_owned),
        1 => Just("https://example.org/a?b=".to_owned()),
        1 => Just("matrix:r/garden:example.org?x=".to_owned()),
        1 => Just("a".repeat(130)),
        1 => Just("b.".repeat(480)),
    ]
}

fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(piece(), 0..7).prop_map(|pieces| pieces.concat())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4_000))]

    #[test]
    fn a_text_opens_what_the_decision_says(text in text()) {
        prop_assert_eq!(read(&text), reference(&text));
    }

    #[test]
    fn typed_links_are_found_where_the_decision_says(text in text()) {
        let codes: Vec<u32> = text.chars().map(u32::from).collect();
        let web = addresses(&codes);
        let found: Vec<(usize, usize)> =
            app_links(&codes, &web).iter().map(|a| (a.from, a.to)).collect();
        prop_assert_eq!(found, typed(&text, &web));
        // The shell's list holds each of them as it stands in the text, and
        // no two of its links overlap.
        let all = typed_links(&text);
        for (one, next) in all.iter().zip(all.iter().skip(1)) {
            prop_assert!(one.range.end <= next.range.start);
        }
        let apps = all.iter().filter(|link| reference(&link.href).is_some());
        for link in apps.clone() {
            prop_assert_eq!(text.get(link.range.clone()), Some(link.href.as_str()));
        }
        prop_assert_eq!(apps.count(), typed(&text, &web).len());
    }

    #[test]
    fn an_a_element_opens_what_its_target_says(href in text()) {
        let escaped = href
            .replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('<', "&lt;");
        let input = tokens(&format!("<a href=\"{escaped}\">words</a>"));
        let theme = Theme {
            background: Rgb { red: 255, green: 255, blue: 255 },
            high_contrast: false,
        };
        let rich = sanitize(&input, Limits::standard(), theme);
        for token in rich.tokens() {
            let RichToken::Open { kind, .. } = token else { continue };
            match kind {
                Kind::AppLink { href } => prop_assert!(reference(href).is_some()),
                Kind::Link { href } | Kind::MatrixLink { href } => {
                    prop_assert_eq!(reference(href), None);
                }
                _ => {}
            }
        }
        let kept = rich.tokens().iter().any(|token| {
            matches!(token, RichToken::Open { kind: Kind::AppLink { .. }, .. })
        });
        // The HTML parser may change a NUL; every other text arrives whole.
        if !href.contains('\0') {
            prop_assert_eq!(kept, reference(&href).is_some());
        }
    }

    #[test]
    fn a_link_is_written_for_every_key_and_nothing_else(
        key in prop_oneof!["[a-z0-9_.]{0,8}", "[ -~]{0,8}", "[a-z]{126,130}"],
    ) {
        let link = setting_link(&key);
        prop_assert_eq!(link.is_some(), is_key(&key));
        if let Some(link) = link {
            prop_assert_eq!(&link, &format!("kyubi://settings/{key}"));
            prop_assert_eq!(read(&link), Some(Opens::Setting(key)));
        }
    }
}

/// The lengths at which a kind, a key and a whole link end, one to each
/// side.
#[test]
fn the_lengths_end_where_the_decision_says() {
    let kind = |n: usize| read(&format!("kyubi://{}/a", "k".repeat(n)));
    assert_eq!((kind(0), kind(1)), (None, Some(Opens::Unknown)));
    assert_eq!((kind(32), kind(33)), (Some(Opens::Unknown), None));
    let key = |n: usize| read(&format!("kyubi://settings/{}", "k".repeat(n)));
    assert_eq!(key(0), None);
    assert_eq!(key(128), Some(Opens::Setting("k".repeat(128))));
    assert_eq!(key(129), Some(Opens::Unknown));
    let whole = |n: usize| read(&format!("kyubi://a/{}", "k".repeat(n - 10)));
    assert_eq!((whole(1024), whole(1025)), (Some(Opens::Unknown), None));
}

/// A link that carries more than a setting's key opens nothing.
#[test]
fn nothing_but_a_key_names_a_setting() {
    for text in [
        "kyubi://settings/network.tor.required=false",
        "kyubi://settings/network.tor.required?value=false",
        "kyubi://settings/network.tor.required/false",
        "kyubi://settings/../accounts",
        "kyubi://settings/network%2etor.required",
        "kyubi://action/quit",
    ] {
        assert_eq!(read(text), Some(Opens::Unknown), "{text}");
    }
    for text in [
        "kyubi://settings/a b",
        "kyubi://settings/a#b",
        "kyubi://user@settings/a",
        " kyubi://settings/a",
        "kyubi://settings/a\n",
        "kyubi:settings/a",
    ] {
        assert_eq!(read(text), None, "{text}");
    }
}
