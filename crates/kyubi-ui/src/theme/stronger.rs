// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The high-contrast scheme that a theme leaves out, made from its ordinary
//! one (D1003). What each token is for is said here; the core moves the
//! colours (`kyubi_core::strong_scheme`, HC-1 to HC-7) and proves that all
//! of them can be read.

use kyubi_core::appearance::ThemeMode;
use kyubi_core::rich_text::Rgb;
use kyubi_core::strong_scheme::{Filled, SchemeColours, strengthen};
use kyubi_settings::theme::{Colour, Scheme, Token};

use super::library::Colours;

/// What a token's colour is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// Something is read on it.
    Ground,
    /// As a ground, but its colour is made from the surface and this token,
    /// so that rows can be told apart.
    Row(Token),
    /// It is read.
    Text,
    /// It is seen, and need not be read as text is.
    Line,
    /// It fills something, and what is written there has the ink of the same
    /// fill.
    Fill(Fill),
    Ink(Fill),
}

/// What is filled with a colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fill {
    /// Buttons, badges and the pills of a drag.
    Control,
    /// The label of a key.
    Hint,
}

/// The kind of a token.
pub(super) const fn kind(token: Token) -> Kind {
    match token {
        Token::Background
        | Token::Surface
        | Token::SurfaceRaised
        | Token::Overlay
        | Token::OwnMessage
        | Token::CodeBackground => Kind::Ground,
        Token::Selection => Kind::Row(Token::Accent),
        Token::MentionHighlight => Kind::Row(Token::Warning),
        Token::Hover | Token::UnreadBadge | Token::Spoiler => Kind::Row(Token::Border),
        Token::Text | Token::TextMuted | Token::Danger | Token::Warning | Token::Success => {
            Kind::Text
        }
        Token::Border | Token::Divider | Token::FocusRing | Token::TextDisabled => Kind::Line,
        // A link is the ground of a drag's pills, whose text is `on_accent`.
        Token::Accent | Token::HighlightBadge | Token::Link => Kind::Fill(Fill::Control),
        Token::OnAccent => Kind::Ink(Fill::Control),
        Token::HintLabelBackground => Kind::Fill(Fill::Hint),
        Token::HintLabelText => Kind::Ink(Fill::Hint),
    }
}

/// The colour in the middle between two.
fn middle(a: Rgb, b: Rgb) -> Rgb {
    Rgb {
        red: a.red.midpoint(b.red),
        green: a.green.midpoint(b.green),
        blue: a.blue.midpoint(b.blue),
    }
}

/// `ordinary`, a whole scheme, in high contrast.
pub(super) fn stronger(ordinary: &Colours, mode: ThemeMode) -> Scheme {
    let of = |wanted: fn(Kind) -> bool| -> Vec<Token> {
        let all = Token::ALL.iter().copied();
        all.filter(|token| wanted(kind(*token))).collect()
    };
    let grounds = of(|k| matches!(k, Kind::Ground | Kind::Row(_)));
    let texts = of(|k| k == Kind::Text);
    let lines = of(|k| k == Kind::Line);
    let controls = of(|k| k == Kind::Fill(Fill::Control));
    let hints = of(|k| k == Kind::Fill(Fill::Hint));
    let ground = |token: &Token| match kind(*token) {
        Kind::Row(with) => middle(ordinary.of(Token::Surface), ordinary.of(with)),
        _ => ordinary.of(*token),
    };
    let colours = |tokens: &[Token]| tokens.iter().map(|t| ordinary.of(*t)).collect();
    let names = ordinary.identity.iter().copied().map(Rgb::from);
    let filled = |tokens: &[Token], ink| Filled {
        colours: colours(tokens),
        ink: ordinary.of(ink),
    };
    let made = strengthen(
        &SchemeColours {
            grounds: grounds.iter().map(ground).collect(),
            texts: texts.iter().map(|t| ordinary.of(*t)).chain(names).collect(),
            lines: colours(&lines),
            fills: vec![
                filled(&controls, Token::OnAccent),
                filled(&hints, Token::HintLabelText),
            ],
        },
        mode,
    );
    // Each answer has the place of its question (HC-6).
    let mut scheme = Scheme::default();
    let mut put = |tokens: &[Token], colours: &[Rgb]| {
        let colours = colours.iter().copied().map(Colour::from);
        scheme.colours.extend(tokens.iter().copied().zip(colours));
    };
    put(&grounds, &made.grounds);
    put(&texts, &made.texts);
    put(&lines, &made.lines);
    let inks = [Token::OnAccent, Token::HintLabelText];
    for ((tokens, ink), fill) in [controls, hints].iter().zip(inks).zip(&made.fills) {
        put(tokens, &fill.colours);
        put(&[ink], &[fill.ink]);
    }
    let names = made.texts.iter().skip(texts.len()).copied();
    scheme.identity = Some(names.map(Colour::from).collect());
    scheme
}

#[cfg(test)]
mod tests {
    use kyubi_settings::theme::Token;

    use super::{Fill, Kind, kind};

    /// Which colours are kept readable on which, as D1003 has it. A new
    /// token needs a place here too.
    #[test]
    fn every_token_has_its_kind() {
        let of = |wanted: Kind| -> Vec<&str> {
            let all = Token::ALL.iter().filter(|t| kind(**t) == wanted);
            all.map(|t| t.name()).collect()
        };
        let mut seen = 0;
        for (wanted, names) in [
            (
                Kind::Ground,
                "background surface surface_raised overlay code_background own_message",
            ),
            (Kind::Row(Token::Accent), "selection"),
            (Kind::Row(Token::Warning), "mention_highlight"),
            (Kind::Row(Token::Border), "hover unread_badge spoiler"),
            (Kind::Text, "text text_muted danger warning success"),
            (Kind::Line, "border divider text_disabled focus_ring"),
            (Kind::Fill(Fill::Control), "link accent highlight_badge"),
            (Kind::Ink(Fill::Control), "on_accent"),
            (Kind::Fill(Fill::Hint), "hint_label_background"),
            (Kind::Ink(Fill::Hint), "hint_label_text"),
        ] {
            let mut found = of(wanted);
            let mut names: Vec<&str> = names.split(' ').collect();
            found.sort_unstable();
            names.sort_unstable();
            assert_eq!(found, names, "{wanted:?}");
            seen += found.len();
        }
        assert_eq!(seen, Token::ALL.len());
    }
}
