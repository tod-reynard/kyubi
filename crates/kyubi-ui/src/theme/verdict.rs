// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the theme editor says of a colour (D889): what it is for in plain
//! words, how it stands out from what it is drawn on, and the nearest
//! colour that can be read, which is the core's (`readable`, D883).

use gpui::Hsla;
use kyubi_core::rich_text::Rgb;
use kyubi_core::theme_lookup::{Contrast, readable};
use kyubi_settings::theme::{Colour, Token};

use super::{Tokens, to_rgb};

/// The colours in the order the editor lists them, each with its name for
/// the user.
pub const COLOURS: [(Token, &str); Token::ALL.len()] = [
    (Token::Accent, "Accent"),
    (Token::Text, "Text"),
    (Token::TextMuted, "Quiet text"),
    (Token::Link, "Links"),
    (Token::Background, "Window bar and rails"),
    (Token::Surface, "Rooms and messages"),
    (Token::SurfaceRaised, "Buttons and message box"),
    (Token::Overlay, "Menus and dialogs"),
    (Token::Selection, "Selected row"),
    (Token::Hover, "Row under the pointer"),
    (Token::MentionHighlight, "Messages that mention you"),
    (Token::OwnMessage, "Your own messages"),
    (Token::CodeBackground, "Code and quotes"),
    (Token::Border, "Edges of controls"),
    (Token::Divider, "Lines between panels"),
    (Token::FocusRing, "Ring around what has the keys"),
    (Token::OnAccent, "Text on the accent"),
    (Token::TextDisabled, "Unavailable text"),
    (Token::Danger, "Errors"),
    (Token::Warning, "Warnings"),
    (Token::Success, "All is well"),
    (Token::UnreadBadge, "Count of unread messages"),
    (Token::HighlightBadge, "Count of mentions"),
    (Token::Spoiler, "Hidden spoilers"),
    (Token::HintLabelBackground, "Key hints"),
    (Token::HintLabelText, "Letters of key hints"),
];

/// A token's name for the user.
pub fn name(token: Token) -> &'static str {
    let found = COLOURS.iter().find(|(of, _)| *of == token);
    found.map_or(token.name(), |(_, name)| name)
}

/// How a colour stands out from what it is drawn on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    /// It is a background, or needs no contrast.
    Free,
    /// It has a contrast to keep.
    Held {
        /// The least contrast it has, to one.
        has: f64,
        /// The contrast it needs, to one.
        needs: f64,
        /// Whether it has it.
        good: bool,
        /// The nearest colour that has it, where there is one.
        fix: Option<Colour>,
    },
}

impl Verdict {
    /// Whether the colour is hard to read.
    pub const fn is_bad(&self) -> bool {
        matches!(self, Self::Held { good: false, .. })
    }
}

/// What is drawn behind a token's colour, and whether the token is text.
fn behind(t: &Tokens, token: Token) -> Option<(Vec<Hsla>, bool)> {
    let panels = t.grounds().to_vec();
    let rows = || t.grounds().into_iter().chain(t.row_grounds()).collect();
    match token {
        Token::Text => Some((rows(), true)),
        Token::TextMuted | Token::Link | Token::Danger | Token::Warning | Token::Success => {
            Some((panels, true))
        }
        Token::Border | Token::FocusRing | Token::Accent => Some((panels, false)),
        Token::OnAccent => Some((vec![t.accent, t.highlight_badge], true)),
        Token::HintLabelText => Some((vec![t.hint_label_background], true)),
        _ => None,
    }
}

/// How the colour of `token` in `t` stands out where it is drawn.
pub fn verdict(t: &Tokens, token: Token) -> Verdict {
    let Some((backs, text)) = behind(t, token) else {
        return Verdict::Free;
    };
    let need = match (text, t.high_contrast) {
        (false, false) => Contrast::Three,
        (true, false) | (false, true) => Contrast::FourAndAHalf,
        (true, true) => Contrast::Seven,
    };
    let needs = match need {
        Contrast::Three => 3.,
        Contrast::FourAndAHalf => 4.5,
        Contrast::Seven => 7.,
    };
    let colour = to_rgb(t.colour(token));
    let backs: Vec<Rgb> = backs.into_iter().map(to_rgb).collect();
    let fix = readable(colour, &backs, need);
    Verdict::Held {
        has: backs
            .iter()
            .map(|back| ratio(colour, *back))
            .fold(f64::INFINITY, f64::min),
        needs,
        good: fix.is_some_and(|fix| Colour::from(fix) == Colour::from(colour)),
        fix: fix.map(Colour::from),
    }
}

/// How many colours of `t` are hard to read.
pub fn hard_to_read(t: &Tokens) -> usize {
    let all = Token::ALL.iter();
    all.filter(|token| verdict(t, **token).is_bad()).count()
}

/// `t` with text and edges that can be read on its own surfaces, for the
/// editor itself, so that a bad choice can always be taken back.
pub fn legible(t: &Tokens) -> Tokens {
    let mut own = t.clone();
    let grounds = [t.surface, t.surface_raised, t.selection, t.hover];
    let on = |colour: Hsla, need| {
        let colour = to_rgb(colour);
        let all = grounds.map(to_rgb);
        // Where no colour can be read on all of them, the panel's own ground
        // comes first.
        readable(colour, &all, need).or_else(|| readable(colour, &all[..1], need))
    };
    let text = if t.high_contrast {
        Contrast::Seven
    } else {
        Contrast::FourAndAHalf
    };
    for (colour, need) in [
        (&mut own.text, text),
        (&mut own.text_muted, text),
        (&mut own.link, text),
        (&mut own.border, Contrast::Three),
        (&mut own.focus_ring, Contrast::Three),
    ] {
        if let Some(readable) = on(*colour, need) {
            *colour = super::drawn(readable);
        }
    }
    own
}

/// WCAG 2.2's contrast ratio of two colours, to be shown. Whether it is
/// enough is the core's answer.
fn ratio(a: Rgb, b: Rgb) -> f64 {
    let luminance = |c: Rgb| {
        let [r, g, b] = [c.red, c.green, c.blue].map(|channel| {
            let c = f64::from(channel) / 255.;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        });
        0.0722_f64.mul_add(b, 0.2126_f64.mul_add(r, 0.7152 * g))
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(test)]
mod tests {
    use kyubi_core::appearance::ThemeMode;
    use kyubi_settings::theme::Token;

    use super::{COLOURS, Verdict, hard_to_read, legible, verdict};
    use crate::theme::{Look, Tokens, to_rgb};

    #[test]
    fn every_colour_has_a_name_of_its_own() {
        for token in Token::ALL {
            assert_eq!(COLOURS.iter().filter(|(t, _)| t == token).count(), 1);
        }
        let names: std::collections::BTreeSet<_> = COLOURS.iter().map(|(_, n)| n).collect();
        assert_eq!(names.len(), COLOURS.len());
    }

    /// Kyubi's own theme has nothing to complain about, and a colour that is
    /// too close to its ground is told, with one that is not.
    #[test]
    fn a_colour_that_is_hard_to_read_is_told_with_the_remedy() {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            for high_contrast in [false, true] {
                let mut t = Tokens::for_look(Look {
                    mode,
                    high_contrast,
                });
                assert_eq!(hard_to_read(&t), 0, "{mode:?} {high_contrast}");
                t.link = t.surface;
                let Verdict::Held { good, fix, has, .. } = verdict(&t, Token::Link) else {
                    panic!("a link has a contrast to keep");
                };
                assert!(!good && has < 1.3);
                t.link = crate::theme::drawn(fix.expect("a remedy").into());
                assert_eq!(hard_to_read(&t), 0);
            }
        }
    }

    /// Text in the colour of its ground is still legible in the editor.
    #[test]
    fn the_editor_stays_legible() {
        let mut t = Tokens::for_look(ThemeMode::Dark);
        t.text = t.surface;
        t.text_muted = t.surface;
        let own = legible(&t);
        for ink in [own.text, own.text_muted] {
            assert!(super::ratio(to_rgb(ink), to_rgb(own.surface)) >= 4.5);
        }
    }
}
