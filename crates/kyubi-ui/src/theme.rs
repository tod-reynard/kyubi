// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! kyubi's two built-in themes, `kyubi-light` and `kyubi-dark`, as colour
//! tokens with the values of the Suzuri design language
//! ([design-language.md](../../docs/design-language.md)). Which one
//! applies is the core's answer (AP-1); theme files come later
//! ([ui-and-keyboard.md](../../docs/ui-and-keyboard.md#theme-files-and-tokens)).

use gpui::{App, Hsla, Pixels, Rems, Rgba, Window, px, rems, rgb};
use kyubi_core::appearance::ThemeMode;
use kyubi_core::rich_text::Rgb;

use crate::assets::{MONO, SANS};

/// The corner radius of a control: a button, an input, a list row.
pub const RADIUS_CONTROL: Pixels = px(5.);
/// The corner radius of an account's avatar in the account strip.
pub const RADIUS_ACCOUNT: Pixels = px(7.);
/// The corner radius of a floating sheet: the palette, a popover.
pub const RADIUS_OVERLAY: Pixels = px(8.);

/// A length the design gives in pixels at the default text size, as a
/// multiple of the text size, so it scales with it.
pub const fn scaled(pixels: f32) -> Rems {
    rems(pixels / 16.)
}

/// The colours the workspace draws with, named as theme files name them.
#[derive(Clone)]
pub struct Tokens {
    /// The window behind everything: the window bar, the space rail, tab
    /// bars and the status line.
    pub background: Hsla,
    /// What is read: timelines, lists and the room tree.
    pub surface: Hsla,
    /// What is lifted off it: the composer, chips and buttons.
    pub surface_raised: Hsla,
    /// What floats: the palette, which-key and dialogs.
    pub overlay: Hsla,
    /// The outline of a control, 3:1 against every surface.
    pub border: Hsla,
    /// The hairline between regions, which carries no meaning alone.
    pub divider: Hsla,
    /// Text.
    pub text: Hsla,
    /// Secondary text: times, counts and placeholders.
    pub text_muted: Hsla,
    /// The text of what is unavailable.
    pub text_disabled: Hsla,
    /// Links, references and the selection's edge.
    pub link: Hsla,
    /// Behind code and quoted text.
    pub code_background: Hsla,
    /// The focused group's frame and the primary control.
    pub accent: Hsla,
    /// Text on `accent` and `highlight_badge`.
    pub on_accent: Hsla,
    /// The keyboard focus ring.
    pub focus_ring: Hsla,
    /// The selected entry or row.
    pub selection: Hsla,
    /// What the pointer is over.
    pub hover: Hsla,
    /// Errors and refusals.
    pub danger: Hsla,
    /// What needs care: an unencrypted room, an unverified device.
    pub warning: Hsla,
    /// What is safe: an encrypted room, a verified device.
    pub success: Hsla,
    /// Behind a message that mentions the account.
    pub mention_highlight: Hsla,
    /// A count of unread messages.
    pub unread_badge: Hsla,
    /// A count of mentions.
    pub highlight_badge: Hsla,
    /// Behind the account's own messages.
    pub own_message: Hsla,
    /// A masked spoiler.
    pub spoiler: Hsla,
    /// A hint label's background.
    pub hint_label_background: Hsla,
    /// A hint label's text.
    pub hint_label_text: Hsla,
    /// The account marker palette, `account_1` to `account_8`: blue,
    /// orange, teal, magenta, green, purple, gold and slate, in palette
    /// order (accounts-and-crypto.md, Account markers).
    pub accounts: [Hsla; 8],
    /// The hashed colours, `hashed_colors` (D106): 24 hues in steps of 15
    /// degrees. [`kyubi_core::theme::user_colour`] picks one by a seed, for
    /// a sender's name and the fallback avatar of a person, a room or a
    /// space.
    pub hashed: [Hsla; 24],
}

/// A built-in theme's values, each `0xRRGGBB`.
struct Values {
    surfaces: [u32; 4],
    lines: [u32; 2],
    text: [u32; 5],
    state: [u32; 8],
    matrix: [u32; 5],
    hints: [u32; 2],
    accounts: [u32; 8],
    hashed: [u32; 24],
}

/// `kyubi-light`.
const LIGHT: Values = Values {
    surfaces: [0x00e7_ecec, 0x00f7_f9f9, 0x00ff_ffff, 0x00ff_ffff],
    lines: [0x006f_7c81, 0x00d3_dcdc],
    text: [
        0x0015_1a1c,
        0x004b_585e,
        0x0084_9297,
        0x000d_6a6d,
        0x00ed_f2f2,
    ],
    state: [
        0x00ba_450b,
        0x00ff_ffff,
        0x00ba_450b,
        0x00d5_ecec,
        0x00e6_ecec,
        0x00b8_1d2b,
        0x0080_5500,
        0x0017_6c40,
    ],
    matrix: [
        0x00fb_e7d6,
        0x00dc_e4e5,
        0x00ba_450b,
        0x00f0_f4f4,
        0x00c8_d3d5,
    ],
    hints: [0x001d_130d, 0x00fd_e6c4],
    accounts: [
        0x0019_5d9e,
        0x00a9_3b1f,
        0x000d_6a6d,
        0x00b2_2b64,
        0x0017_6c40,
        0x0074_39ae,
        0x0080_5500,
        0x0040_4dc2,
    ],
    hashed: [
        0x009c_3535,
        0x0099_3b1c,
        0x008f_4700,
        0x0075_5902,
        0x0063_6300,
        0x004e_6900,
        0x003b_6e09,
        0x002e_6e18,
        0x0022_7022,
        0x0012_702a,
        0x0000_7038,
        0x0000_6e52,
        0x0000_6b6b,
        0x0000_678a,
        0x0017_5ea6,
        0x003d_58a8,
        0x0051_51a8,
        0x0061_4ba3,
        0x0070_4699,
        0x007c_428f,
        0x0085_3d85,
        0x008c_3b78,
        0x0094_3565,
        0x0099_344d,
    ],
};

/// `kyubi-dark`.
const DARK: Values = Values {
    surfaces: [0x0011_1415, 0x0017_1b1d, 0x001f_2427, 0x0025_2b2e],
    lines: [0x0071_7e84, 0x0029_3034],
    text: [
        0x00ed_f1f1,
        0x009c_aab0,
        0x005f_6c72,
        0x005b_c7c5,
        0x0013_1719,
    ],
    state: [
        0x00ea_742e,
        0x001a_0b03,
        0x00ff_9552,
        0x001b_3336,
        0x0021_272b,
        0x00ff_7e85,
        0x00e8_b944,
        0x0053_ca8a,
    ],
    matrix: [
        0x0036_2216,
        0x002d_363a,
        0x00ea_742e,
        0x001b_2023,
        0x0031_3b40,
    ],
    hints: [0x00fd_e6c4, 0x001e_120a],
    accounts: [
        0x006e_b4f5,
        0x00eb_7b62,
        0x005b_c7c5,
        0x00f2_80a8,
        0x0069_c982,
        0x00ba_92f5,
        0x00e6_b543,
        0x009f_a6ff,
    ],
    hashed: [
        0x00ed_8a8a,
        0x00ed_8d6d,
        0x00e3_984d,
        0x00c9_a740,
        0x00b2_b24b,
        0x00a0_b858,
        0x008f_ba65,
        0x0081_bd6d,
        0x0077_bf77,
        0x006d_c282,
        0x0059_c28d,
        0x003f_c4a3,
        0x0008_c2c2,
        0x0037_bae6,
        0x0068_b0f7,
        0x008c_a7fa,
        0x00a0_a0fa,
        0x00b1_9bf2,
        0x00be_95e8,
        0x00cc_90e0,
        0x00d6_8dd6,
        0x00db_8cc8,
        0x00e6_8ab8,
        0x00eb_88a1,
    ],
};

impl Tokens {
    /// The tokens of the theme for `mode`.
    pub fn for_mode(mode: ThemeMode) -> Self {
        let v = match mode {
            ThemeMode::Light => &LIGHT,
            ThemeMode::Dark => &DARK,
        };
        let hsla = |hex: u32| Hsla::from(rgb(hex));
        let [background, surface, surface_raised, overlay] = v.surfaces.map(hsla);
        let [border, divider] = v.lines.map(hsla);
        let [text, text_muted, text_disabled, link, code_background] = v.text.map(hsla);
        let [
            accent,
            on_accent,
            focus_ring,
            selection,
            hover,
            danger,
            warning,
            success,
        ] = v.state.map(hsla);
        let [
            mention_highlight,
            unread_badge,
            highlight_badge,
            own_message,
            spoiler,
        ] = v.matrix.map(hsla);
        let [hint_label_background, hint_label_text] = v.hints.map(hsla);
        Self {
            background,
            surface,
            surface_raised,
            overlay,
            border,
            divider,
            text,
            text_muted,
            text_disabled,
            link,
            code_background,
            accent,
            on_accent,
            focus_ring,
            selection,
            hover,
            danger,
            warning,
            success,
            mention_highlight,
            unread_badge,
            highlight_badge,
            own_message,
            spoiler,
            hint_label_background,
            hint_label_text,
            accounts: v.accounts.map(hsla),
            hashed: v.hashed.map(hsla),
        }
    }

    /// The colour of account marker `colour`, or the accent for a place
    /// the palette does not have.
    pub fn account(&self, colour: u8) -> Hsla {
        self.accounts
            .get(usize::from(colour))
            .copied()
            .unwrap_or(self.accent)
    }

    /// The hashed colour of the person, room or space whose seed is `seed`:
    /// the palette's entry the core picks, or plain text when it picks
    /// none.
    pub fn hashed(&self, seed: u64) -> Hsla {
        let colours = self.hashed.map(to_rgb);
        kyubi_core::theme::user_colour(seed, &colours)
            .and_then(|i| self.hashed.get(i).copied())
            .unwrap_or(self.text)
    }
}

/// A colour as the core reads it.
pub fn to_rgb(colour: Hsla) -> Rgb {
    let rgba: Rgba = colour.into();
    let channel = |c: f32| {
        // Rounded and clamped into 0..=255 first, so the cast keeps it.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the value is clamped to 0..=255 before the cast"
        )]
        let byte = (c * 255.0).round().clamp(0.0, 255.0) as u8;
        byte
    };
    Rgb {
        red: channel(rgba.r),
        green: channel(rgba.g),
        blue: channel(rgba.b),
    }
}

/// Draws gpui-component's own widgets (inputs, the palette's list, the
/// title bar) in `mode`'s tokens and kyubi's typefaces.
pub fn apply_to_components(mode: ThemeMode, window: &mut Window, cx: &mut App) {
    let component_mode = match mode {
        ThemeMode::Light => gpui_component::ThemeMode::Light,
        ThemeMode::Dark => gpui_component::ThemeMode::Dark,
    };
    gpui_component::Theme::change(component_mode, Some(window), cx);
    let t = Tokens::for_mode(mode);
    gpui_component::Theme::update(cx, |theme| {
        theme.font_family = SANS.into();
        theme.mono_font_family = MONO.into();
        theme.radius = RADIUS_CONTROL;
        theme.radius_lg = RADIUS_OVERLAY;
        // The composer and the filter fields sit in clipped panels, which
        // would cut a ring drawn outside them.
        theme.focus_ring = false;
        let c = &mut theme.colors;
        c.background = t.surface;
        c.foreground = t.text;
        c.border = t.divider;
        c.input = t.divider;
        c.caret = t.accent;
        c.ring = t.focus_ring;
        c.selection = t.selection;
        c.muted = t.surface_raised;
        c.muted_foreground = t.text_muted;
        c.accent = t.hover;
        c.accent_foreground = t.text;
        c.primary = t.accent;
        c.primary_hover = t.accent;
        c.primary_active = t.accent;
        c.primary_foreground = t.on_accent;
        c.secondary = t.surface_raised;
        c.secondary_hover = t.hover;
        c.secondary_active = t.selection;
        c.secondary_foreground = t.text;
        c.danger = t.danger;
        c.danger_hover = t.danger;
        c.danger_active = t.danger;
        c.danger_foreground = t.background;
        c.warning = t.warning;
        c.success = t.success;
        c.link = t.link;
        c.link_hover = t.link;
        c.link_active = t.link;
        c.popover = t.overlay;
        c.popover_foreground = t.text;
        c.list = t.surface;
        c.list_hover = t.hover;
        c.list_active = t.selection;
        c.list_active_border = t.link;
        c.title_bar = t.background;
        c.title_bar_border = t.divider;
        c.scrollbar_thumb = t.border.opacity(0.45);
        c.scrollbar_thumb_hover = t.border.opacity(0.8);
        c.window_border = t.divider;
    });
}

#[cfg(test)]
mod tests {
    use kyubi_core::appearance::ThemeMode;
    use kyubi_core::theme::{Need, ThemeColours, Token, contrast_findings, meets};

    use super::{Tokens, to_rgb};

    const MODES: [ThemeMode; 2] = [ThemeMode::Light, ThemeMode::Dark];

    /// The contrast validator (verification.md §37) finds nothing in
    /// either built-in theme but the text of what is unavailable, which WCAG
    /// asks nothing of (SC 1.4.3) and which the language keeps faint.
    #[test]
    fn the_built_in_themes_have_their_contrast() {
        for mode in MODES {
            let t = Tokens::for_mode(mode);
            let found = contrast_findings(&ThemeColours {
                background: to_rgb(t.background),
                surface: to_rgb(t.surface),
                surface_raised: to_rgb(t.surface_raised),
                overlay: to_rgb(t.overlay),
                text: to_rgb(t.text),
                text_muted: to_rgb(t.text_muted),
                text_disabled: to_rgb(t.text_disabled),
                link: to_rgb(t.link),
                focus_ring: to_rgb(t.focus_ring),
                border: to_rgb(t.border),
                accent: to_rgb(t.accent),
                accounts: t.accounts.map(to_rgb).to_vec(),
                hint_label_text: to_rgb(t.hint_label_text),
                hint_label_background: to_rgb(t.hint_label_background),
            });
            assert!(
                found.iter().all(|f| f.fore == Token::TextDisabled),
                "{} pairs lack their contrast",
                found.len()
            );
        }
    }

    /// What the validator does not check: a sender's name on every
    /// background a message has, a room's or a space's name on the rails,
    /// the room list, the tabs and the composer (D116), and text on the
    /// filled controls.
    #[test]
    fn names_and_filled_controls_can_be_read() {
        for mode in MODES {
            let t = Tokens::for_mode(mode);
            for (at, user) in t.hashed.into_iter().enumerate() {
                for (on, back) in [
                    ("background", t.background),
                    ("raised", t.surface_raised),
                    ("surface", t.surface),
                    ("selection", t.selection),
                    ("mention", t.mention_highlight),
                    ("own", t.own_message),
                    ("hover", t.hover),
                ] {
                    assert!(
                        meets(to_rgb(user), to_rgb(back), Need::Text),
                        "hashed colour {at} on {on}"
                    );
                }
            }
            for (name, fore, back) in [
                ("accent", t.on_accent, t.accent),
                ("mentions", t.on_accent, t.highlight_badge),
                ("unread", t.text, t.unread_badge),
                ("selection", t.text, t.selection),
                ("code", t.text, t.code_background),
                ("danger", t.danger, t.surface),
                ("warning", t.warning, t.surface),
                ("success", t.success, t.surface),
            ] {
                assert!(meets(to_rgb(fore), to_rgb(back), Need::Text), "{name}");
            }
        }
    }

    /// Every sender's seed has a colour, and the two themes give one seed
    /// the same place, so a person keeps their hue across a theme change.
    #[test]
    fn a_senders_hue_stays_across_themes() {
        let [light, dark] = MODES.map(Tokens::for_mode);
        for seed in 0..360 {
            let place = |t: &Tokens| {
                let colour = t.hashed(seed);
                t.hashed.iter().position(|c| *c == colour)
            };
            let (a, b) = (place(&light), place(&dark));
            let (Some(a), Some(b)) = (a, b) else {
                panic!("seed {seed} has no colour")
            };
            let apart = a.abs_diff(b);
            assert!(apart.min(24 - apart) <= 1, "seed {seed}: {a} and {b}");
        }
    }
}
