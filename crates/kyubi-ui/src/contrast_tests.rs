// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the theme contrast check in `kyubi_core::theme` (component 37
//! of verification.md, BC-1 to BC-5), kept in the shell that will consume
//! it because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! They check that the specification says what was meant: the ratio against
//! WCAG 2.2's own formula in floating point, and the pairs against the
//! sentence in ui-and-keyboard.md's Theme files and tokens, written here as
//! a table.

use kyubi_core::rich_text::Rgb;
use kyubi_core::theme::{ContrastFinding, Need, ThemeColours, Token, contrast_findings, meets};

const fn rgb(red: u8, green: u8, blue: u8) -> Rgb {
    Rgb { red, green, blue }
}

const BLACK: Rgb = rgb(0, 0, 0);
const WHITE: Rgb = rgb(255, 255, 255);

/// WCAG 2.2's relative luminance, from its definition: each channel made
/// linear, then weighted.
fn luminance(colour: Rgb) -> f64 {
    let linear = |channel: u8| {
        let c = f64::from(channel) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(colour.red) + 0.7152 * linear(colour.green) + 0.0722 * linear(colour.blue)
}

/// WCAG 2.2's contrast ratio of two colours.
fn ratio(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

fn wanted(need: Need) -> f64 {
    match need {
        Need::Text => 4.5,
        Need::NonText => 3.0,
    }
}

/// A spread of colours: greys, the primaries and mixes at several levels.
fn colours() -> Vec<Rgb> {
    let levels = [
        0_u8, 1, 23, 64, 100, 117, 118, 119, 128, 148, 149, 180, 200, 254, 255,
    ];
    let mut all = Vec::new();
    for red in levels {
        for green in [0_u8, 64, 118, 149, 200, 255] {
            for blue in [0_u8, 119, 255] {
                all.push(rgb(red, green, blue));
            }
        }
    }
    all
}

/// BC-1: the answer is WCAG's. The core rounds each channel's linear value
/// to a ten-thousandth, so a pair within a hundredth of a ratio may be
/// judged either way; every other pair is judged as the formula judges it.
#[test]
fn a_contrast_is_wcags_ratio() {
    let colours = colours();
    let mut near = 0_u32;
    for &a in &colours {
        for &b in &colours {
            for need in [Need::Text, Need::NonText] {
                let ratio = ratio(a, b);
                let ok = meets(a, b, need);
                assert_eq!(ok, meets(b, a, need), "{a:?} {b:?}: either way round");
                if ratio >= wanted(need) + 0.01 {
                    assert!(ok, "{a:?} on {b:?} is {ratio}");
                } else if ratio <= wanted(need) - 0.01 {
                    assert!(!ok, "{a:?} on {b:?} is {ratio}");
                } else {
                    near += 1;
                }
                if need == Need::Text && ok {
                    assert!(meets(a, b, Need::NonText), "4.5:1 is more than 3:1");
                }
            }
        }
    }
    // The band around the ratios is thin: almost every pair is decided.
    let pairs = u32::try_from(colours.len() * colours.len() * 2).expect("a small count");
    assert!(near * 50 < pairs, "{near} of {pairs} pairs near a ratio");
}

/// BC-1: every pair of greys, and the cases anyone can check by hand.
#[test]
fn greys_and_the_known_cases() {
    for a in 0..=255_u8 {
        for b in 0..=255_u8 {
            let (ga, gb) = (rgb(a, a, a), rgb(b, b, b));
            let ratio = ratio(ga, gb);
            for need in [Need::Text, Need::NonText] {
                if (ratio - wanted(need)).abs() >= 0.01 {
                    assert_eq!(
                        meets(ga, gb, need),
                        ratio >= wanted(need),
                        "grey {a} on grey {b}"
                    );
                }
            }
        }
    }
    for need in [Need::Text, Need::NonText] {
        assert!(meets(BLACK, WHITE, need), "black on white is 21:1");
        assert!(!meets(WHITE, WHITE, need), "a colour on itself is 1:1");
        assert!(!meets(rgb(40, 90, 200), rgb(40, 90, 200), need));
    }
    // #767676 on white is 4.54:1 and #777777 is 4.48:1, the usual example.
    assert!(meets(rgb(0x76, 0x76, 0x76), WHITE, Need::Text));
    assert!(!meets(rgb(0x77, 0x77, 0x77), WHITE, Need::Text));
    // #949494 on white is 3.03:1 and #959595 is 2.99:1.
    assert!(meets(rgb(0x94, 0x94, 0x94), WHITE, Need::NonText));
    assert!(!meets(rgb(0x95, 0x95, 0x95), WHITE, Need::NonText));
}

/// A theme of black on white: every text token and every indicator black,
/// every surface white, with `accounts` account colours.
fn plain(accounts: usize) -> ThemeColours {
    ThemeColours {
        background: WHITE,
        surface: WHITE,
        surface_raised: WHITE,
        overlay: WHITE,
        text: BLACK,
        text_muted: BLACK,
        text_disabled: BLACK,
        link: BLACK,
        focus_ring: BLACK,
        border: BLACK,
        accent: BLACK,
        accounts: vec![BLACK; accounts],
        hint_label_text: BLACK,
        hint_label_background: WHITE,
    }
}

const SURFACES: [Token; 4] = [
    Token::Background,
    Token::Surface,
    Token::SurfaceRaised,
    Token::Overlay,
];

/// The design's sentence as a table, in the order the findings come in:
/// "text tokens against their surfaces for 4.5:1 contrast and `focus_ring`,
/// `border`, `accent` and the account colours for 3:1", then the hint
/// labels.
fn pairs(accounts: usize) -> Vec<ContrastFinding> {
    let mut all = Vec::new();
    for back in SURFACES {
        for fore in [
            Token::Text,
            Token::TextMuted,
            Token::TextDisabled,
            Token::Link,
        ] {
            all.push(ContrastFinding {
                fore,
                back,
                need: Need::Text,
            });
        }
        let accounts = (0..accounts).map(Token::Account);
        for fore in [Token::FocusRing, Token::Border, Token::Accent]
            .into_iter()
            .chain(accounts)
        {
            all.push(ContrastFinding {
                fore,
                back,
                need: Need::NonText,
            });
        }
    }
    all.push(ContrastFinding {
        fore: Token::HintLabelText,
        back: Token::HintLabelBackground,
        need: Need::Text,
    });
    all
}

fn set(theme: &mut ThemeColours, token: Token, colour: Rgb) {
    match token {
        Token::Background => theme.background = colour,
        Token::Surface => theme.surface = colour,
        Token::SurfaceRaised => theme.surface_raised = colour,
        Token::Overlay => theme.overlay = colour,
        Token::Text => theme.text = colour,
        Token::TextMuted => theme.text_muted = colour,
        Token::TextDisabled => theme.text_disabled = colour,
        Token::Link => theme.link = colour,
        Token::FocusRing => theme.focus_ring = colour,
        Token::Border => theme.border = colour,
        Token::Accent => theme.accent = colour,
        Token::Account(position) => theme.accounts[position] = colour,
        Token::HintLabelText => theme.hint_label_text = colour,
        Token::HintLabelBackground => theme.hint_label_background = colour,
    }
}

/// BC-2 to BC-4: a theme of black on white has no finding; a theme of one
/// colour fails every pair of the table, in the table's order, each once.
#[test]
fn the_pairs_are_the_designs() {
    for accounts in [0, 1, 8, 11] {
        let none: [ContrastFinding; 0] = [];
        assert_eq!(contrast_findings(&plain(accounts)), none);
        let mut grey = plain(accounts);
        for pair in pairs(accounts) {
            set(&mut grey, pair.fore, rgb(128, 128, 128));
            set(&mut grey, pair.back, rgb(128, 128, 128));
        }
        let found = contrast_findings(&grey);
        assert_eq!(found, pairs(accounts), "{accounts} account colours");
        assert_eq!(found.len(), 4 * (7 + accounts) + 1);
    }
}

/// BC-2, BC-3: changing one foreground fails exactly its pairs. A grey of
/// 3.5:1 on white fails as text and passes as an indicator.
#[test]
fn one_colour_fails_exactly_its_pairs() {
    let weak = rgb(0x88, 0x88, 0x88);
    assert!(!meets(weak, WHITE, Need::Text) && meets(weak, WHITE, Need::NonText));
    let faint = rgb(0xdd, 0xdd, 0xdd);
    assert!(!meets(faint, WHITE, Need::NonText));
    let table = pairs(8);
    for token in [
        Token::Text,
        Token::TextMuted,
        Token::TextDisabled,
        Token::Link,
        Token::FocusRing,
        Token::Border,
        Token::Accent,
        Token::Account(0),
        Token::Account(7),
        Token::HintLabelText,
    ] {
        let mut theme = plain(8);
        set(&mut theme, token, weak);
        let wanted: Vec<ContrastFinding> = table
            .iter()
            .copied()
            .filter(|pair| pair.fore == token && pair.need == Need::Text)
            .collect();
        assert_eq!(contrast_findings(&theme), wanted, "{token:?} at 3.5:1");
        set(&mut theme, token, faint);
        let wanted: Vec<ContrastFinding> = table
            .iter()
            .copied()
            .filter(|pair| pair.fore == token)
            .collect();
        assert_eq!(contrast_findings(&theme), wanted, "{token:?} at 1.4:1");
    }
    // One dark surface fails every pair on it and no other.
    for back in SURFACES {
        let mut theme = plain(8);
        set(&mut theme, back, BLACK);
        let wanted: Vec<ContrastFinding> = table
            .iter()
            .copied()
            .filter(|pair| pair.back == back)
            .collect();
        assert_eq!(contrast_findings(&theme), wanted, "{back:?} black");
    }
    // The hint labels' background is read for the hint labels alone.
    let mut theme = plain(8);
    set(&mut theme, Token::HintLabelBackground, BLACK);
    assert_eq!(contrast_findings(&theme), [table[table.len() - 1]]);
}
