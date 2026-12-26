// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! kyubi's four built-in themes, `kyubi-light`, `kyubi-dark` and the
//! high-contrast one of each (D400), as colour tokens with the values of
//! the Suzuri design language
//! ([design-language.md](../../docs/design-language.md)). Whether a light
//! or a dark one applies is the core's answer (AP-1), and
//! `appearance.contrast` says which of its two; theme files come later
//! ([ui-and-keyboard.md](../../docs/ui-and-keyboard.md#theme-files-and-tokens)).

use std::sync::{Arc, OnceLock};

use gpui::{App, Hsla, Pixels, Rems, Rgba, Window, WindowAppearance, px, rems, rgb};
use kyubi_core::appearance::{self, AppearanceMode, ContrastSetting, OsAppearance, ThemeMode};
use kyubi_core::identity::{Palette, identity_colour};
use kyubi_core::palette::{Expansion, expand_palette};
use kyubi_core::rich_text::Rgb;
use kyubi_core::theme::ThemeColours;
use kyubi_settings::groups::{self, Zoom};

use crate::assets::{MONO, SANS};
use crate::os_contrast;

/// The corner radius of a control: a button, an input, a list row.
pub const RADIUS_CONTROL: Rems = scaled(5.);
/// The corner radius of an account's avatar in the account strip.
pub const RADIUS_ACCOUNT: Rems = scaled(7.);
/// The corner radius of a floating sheet: the palette, a popover.
pub const RADIUS_OVERLAY: Rems = scaled(8.);

/// The size of the workspace's text, a message's body among it, in design
/// pixels.
pub const TEXT: f32 = 13.5;

/// A length the design gives in pixels at the default text size, as a
/// multiple of the text size, so it scales with it, and with the interface
/// zoom (D170). Everything but a hairline is sized by this, never by `px`.
pub const fn scaled(pixels: f32) -> Rems {
    rems(pixels / TEXT_SIZE)
}

/// The text size at 100 %, in logical pixels: what [`scaled`] divides by.
const TEXT_SIZE: f32 = 16.;
/// The size of gpui-component's monospace text at 100 %, its own default.
const MONO_SIZE: f32 = 13.;

/// The window's text size at `zoom` (D170).
pub fn text_size(zoom: Zoom) -> Pixels {
    // At most 300, so the conversion is exact.
    let percent = f32::from(u16::try_from(zoom.get()).unwrap_or(u16::MAX));
    px(TEXT_SIZE * percent / 100.)
}

/// Which built-in theme is drawn: light or dark, and whether it is the
/// high-contrast one of the two (D400).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    /// Light or dark.
    pub mode: ThemeMode,
    /// Whether text has 7:1 and nothing is drawn fainter than its token.
    pub high_contrast: bool,
}

impl Look {
    /// The theme the settings ask for in `window`, by the core's answer
    /// (AP-1 to AP-6). The conversions of `WindowAppearance` and of the two
    /// settings are the only shell part.
    pub(crate) fn wanted(setting: &groups::Appearance, window: &Window, cx: &App) -> Self {
        let os = match window.appearance() {
            WindowAppearance::Light | WindowAppearance::VibrantLight => OsAppearance::Light,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => OsAppearance::Dark,
        };
        let mode = match setting.mode {
            groups::AppearanceMode::System => AppearanceMode::System,
            groups::AppearanceMode::Light => AppearanceMode::Light,
            groups::AppearanceMode::Dark => AppearanceMode::Dark,
        };
        let contrast = match setting.contrast {
            groups::Contrast::System => ContrastSetting::System,
            groups::Contrast::Normal => ContrastSetting::Normal,
            groups::Contrast::High => ContrastSetting::High,
        };
        Self {
            mode: appearance::resolve(mode, os),
            high_contrast: appearance::use_high_contrast(contrast, os_contrast::now(cx)),
        }
    }
}

/// The theme of ordinary contrast.
impl From<ThemeMode> for Look {
    fn from(mode: ThemeMode) -> Self {
        Self {
            mode,
            high_contrast: false,
        }
    }
}

/// The colours the workspace draws with, named as theme files name them.
#[derive(Clone)]
pub struct Tokens {
    /// Whether the theme is a high-contrast one (D400): what is faint by
    /// choice is then drawn in full ([`Tokens::faint`]), a message's own
    /// colours are left out and a masked spoiler says that it is one.
    pub high_contrast: bool,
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
    /// The identity palette (D116, D117): the theme's anchors, grown from
    /// them by the core when the theme allows it and the user's
    /// `appearance.expand_palette` is on. [`Tokens::hashed`] picks one of its
    /// colours by a seed, for everything that names a person, a room or a
    /// space.
    pub identity: Arc<IdentityPalette>,
}

/// A theme's identity palette: its colours, the anchors first, and the
/// core's [`Palette`] of their points, made once per theme and switch.
pub struct IdentityPalette {
    /// The colours, as drawn: the anchors, then those the core added.
    pub colours: Vec<Hsla>,
    /// How many of them are the theme's anchors.
    pub anchors: usize,
    /// The colours' points, which a seed's colour is chosen over (UC-8).
    palette: Palette,
}

/// How the built-in themes bound their palettes' growth (D117, D120): an
/// added colour lies within 0.07 of the anchors' Oklab lightness and 0.05 of
/// their chroma at its hue, and at least 0.04 from every other colour.
pub const EXPANSION: Expansion = Expansion {
    allowed: true,
    lightness_band: 70_000,
    chroma_band: 50_000,
    gap: 40_000,
};

/// A built-in theme's values, each `0xRRGGBB`.
struct Values {
    surfaces: [u32; 4],
    lines: [u32; 2],
    text: [u32; 5],
    state: [u32; 8],
    matrix: [u32; 5],
    hints: [u32; 2],
    /// The identity palette's anchors (D116): eight hues 45 degrees apart,
    /// every third of Suzuri's 24 `hashed_colors`.
    anchors: [u32; 8],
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
    anchors: [
        0x009c_3535,
        0x0075_5902,
        0x003b_6e09,
        0x0012_702a,
        0x0000_6b6b,
        0x003d_58a8,
        0x0070_4699,
        0x008c_3b78,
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
    anchors: [
        0x00ed_8a8a,
        0x00c9_a740,
        0x008f_ba65,
        0x006d_c282,
        0x0008_c2c2,
        0x008c_a7fa,
        0x00be_95e8,
        0x00db_8cc8,
    ],
};

/// `kyubi-high-contrast-light`.
const HIGH_CONTRAST_LIGHT: Values = Values {
    surfaces: [0x00eb_f0f0, 0x00ff_ffff, 0x00ff_ffff, 0x00ff_ffff],
    lines: [0x004c_585d, 0x00b0_bdc2],
    text: [
        0x0008_0b0c,
        0x002f_3b40,
        0x0057_656b,
        0x0005_474a,
        0x00e9_efef,
    ],
    state: [
        0x008f_2f03,
        0x00ff_ffff,
        0x008f_2f03,
        0x00d3_ecec,
        0x00e2_eaea,
        0x0087_0b18,
        0x0057_3700,
        0x0009_4a29,
    ],
    matrix: [
        0x00fd_e6d2,
        0x00dc_e5e6,
        0x008f_2f03,
        0x00f2_f6f6,
        0x00b7_c4c7,
    ],
    hints: [0x0008_0b0c, 0x00ff_f0ce],
    anchors: [
        0x0075_1e1e,
        0x0054_3f00,
        0x0028_4f00,
        0x0000_5214,
        0x0000_4c4c,
        0x0024_3c82,
        0x0051_2d75,
        0x0069_2157,
    ],
};

/// `kyubi-high-contrast-dark`.
const HIGH_CONTRAST_DARK: Values = Values {
    surfaces: [0x0007_090a, 0x000d_1011, 0x0015_1a1c, 0x001a_2023],
    lines: [0x009c_aab0, 0x0036_4045],
    text: [
        0x00ff_ffff,
        0x00c9_d6db,
        0x0089_989f,
        0x007c_e8e6,
        0x000a_0d0e,
    ],
    state: [
        0x00ff_934a,
        0x0007_090a,
        0x00ff_b378,
        0x0012_3438,
        0x001a_2225,
        0x00ff_a5ab,
        0x00ff_d56b,
        0x007c_e8ae,
    ],
    matrix: [
        0x0036_1d0b,
        0x0022_2c30,
        0x00ff_934a,
        0x0012_1719,
        0x002b_363b,
    ],
    hints: [0x00ff_e8b8, 0x0007_090a],
    anchors: [
        0x00ff_b2b2,
        0x00e6_c86e,
        0x00b2_db88,
        0x0090_e0a4,
        0x005f_e3e3,
        0x00b8_c9ff,
        0x00db_b8ff,
        0x00fc_ace8,
    ],
};

impl Tokens {
    /// The tokens of the theme `look` names, with its identity palette grown
    /// (`appearance.expand_palette`'s default).
    pub fn for_look(look: impl Into<Look>) -> Self {
        Self::with_expansion(look, true)
    }

    /// The tokens of the theme `look` names, with its identity palette grown
    /// from its anchors when `expand` is on and the theme allows it.
    pub fn with_expansion(look: impl Into<Look>, expand: bool) -> Self {
        let look = look.into();
        let v = match (look.mode, look.high_contrast) {
            (ThemeMode::Light, false) => &LIGHT,
            (ThemeMode::Dark, false) => &DARK,
            (ThemeMode::Light, true) => &HIGH_CONTRAST_LIGHT,
            (ThemeMode::Dark, true) => &HIGH_CONTRAST_DARK,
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
        let mut tokens = Self {
            high_contrast: look.high_contrast,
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
            identity: Arc::new(IdentityPalette::of(Vec::new())),
        };
        tokens.identity = grown(look, expand, || {
            IdentityPalette::grown(&v.anchors.map(hex_rgb), &tokens.contrast_colours(), expand)
        });
        tokens
    }

    /// `colour` at `share` of its strength, for what is drawn faint beside
    /// the rest; in full in a high-contrast theme.
    pub fn faint(&self, colour: Hsla, share: f32) -> Hsla {
        if self.high_contrast {
            colour
        } else {
            colour.opacity(share)
        }
    }

    /// How opaque an element drawn faint at `share` is: whole in a
    /// high-contrast theme. A test holds every faded element to it.
    pub const fn fade(&self, share: f32) -> f32 {
        if self.high_contrast { 1. } else { share }
    }

    /// The colours the contrast validator and the palette's growth read.
    pub fn contrast_colours(&self) -> ThemeColours {
        ThemeColours {
            background: to_rgb(self.background),
            surface: to_rgb(self.surface),
            surface_raised: to_rgb(self.surface_raised),
            overlay: to_rgb(self.overlay),
            text: to_rgb(self.text),
            text_muted: to_rgb(self.text_muted),
            text_disabled: to_rgb(self.text_disabled),
            link: to_rgb(self.link),
            focus_ring: to_rgb(self.focus_ring),
            border: to_rgb(self.border),
            accent: to_rgb(self.accent),
            hint_label_text: to_rgb(self.hint_label_text),
            hint_label_background: to_rgb(self.hint_label_background),
        }
    }

    /// The identity colour of the person, room or space whose seed is
    /// `seed`: the palette's colour the core picks (UC-7 to UC-11), or plain
    /// text when it picks none.
    pub fn hashed(&self, seed: u64) -> Hsla {
        identity_colour(seed, &self.identity.palette)
            .and_then(|i| self.identity.colours.get(i).copied())
            .unwrap_or(self.text)
    }
}

impl IdentityPalette {
    /// A palette of `colours`, all of them anchors.
    fn of(colours: Vec<Rgb>) -> Self {
        let anchors = colours.len();
        Self::made(colours, anchors)
    }

    /// The palette the core grows from `anchors` on the theme's surfaces,
    /// within the built-in themes' bounds, when `expand` is on (PX-1 to
    /// PX-8).
    fn grown(anchors: &[Rgb], theme: &ThemeColours, expand: bool) -> Self {
        Self::made(
            expand_palette(anchors, theme, EXPANSION, expand),
            anchors.len(),
        )
    }

    fn made(colours: Vec<Rgb>, anchors: usize) -> Self {
        let drawn = colours
            .iter()
            .map(|c| Hsla::from(rgb(rgb_hex(*c))))
            .collect();
        Self {
            colours: drawn,
            anchors,
            palette: Palette::new(colours, anchors),
        }
    }
}

/// A built-in theme's identity palette, grown once per process for each
/// theme and switch: the growth walks the sRGB grid, which a theme change or
/// a new view should not pay again.
fn grown(look: Look, expand: bool, make: impl FnOnce() -> IdentityPalette) -> Arc<IdentityPalette> {
    type Cell = OnceLock<Arc<IdentityPalette>>;
    // By light and dark, then contrast, then the switch.
    static LIGHT: [[Cell; 2]; 2] = [const { [const { OnceLock::new() }; 2] }; 2];
    static DARK: [[Cell; 2]; 2] = [const { [const { OnceLock::new() }; 2] }; 2];
    let [normal, high] = match look.mode {
        ThemeMode::Light => &LIGHT,
        ThemeMode::Dark => &DARK,
    };
    let [anchors, grown] = if look.high_contrast { high } else { normal };
    let cell = if expand { grown } else { anchors };
    Arc::clone(cell.get_or_init(|| Arc::new(make())))
}

/// A colour `0xRRGGBB` as the core reads it.
const fn hex_rgb(hex: u32) -> Rgb {
    let [_, red, green, blue] = hex.to_be_bytes();
    Rgb { red, green, blue }
}

/// A colour as `0xRRGGBB`.
fn rgb_hex(colour: Rgb) -> u32 {
    u32::from_be_bytes([0, colour.red, colour.green, colour.blue])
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
/// title bar) in the tokens of `look` and kyubi's typefaces, at `zoom` percent.
///
/// The theme's text size is what gpui-component's `Root` gives each window
/// as its `rem` at every frame, so setting it here is what zooms the whole
/// interface (D170).
pub fn apply_to_components(look: Look, zoom: Zoom, window: &mut Window, cx: &mut App) {
    let component_mode = match look.mode {
        ThemeMode::Light => gpui_component::ThemeMode::Light,
        ThemeMode::Dark => gpui_component::ThemeMode::Dark,
    };
    gpui_component::Theme::change(component_mode, Some(window), cx);
    let t = Tokens::for_look(look);
    gpui_component::Theme::update(cx, |theme| {
        theme.font_family = SANS.into();
        theme.mono_font_family = MONO.into();
        let text = text_size(zoom);
        theme.font_size = text;
        theme.mono_font_size = scaled(MONO_SIZE).to_pixels(text);
        theme.radius = RADIUS_CONTROL.to_pixels(text);
        theme.radius_lg = RADIUS_OVERLAY.to_pixels(text);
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
        c.scrollbar_thumb = t.faint(t.border, 0.45);
        c.scrollbar_thumb_hover = t.faint(t.border, 0.8);
        c.window_border = t.divider;
    });
}

/// Whether look-alike Matrix IDs share a colour more often than chance
/// (D123).
#[cfg(test)]
mod separation_tests;

#[cfg(test)]
mod tests {
    use kyubi_core::appearance::ThemeMode;
    use kyubi_core::theme::{Need, Token, contrast_findings, meets};

    use kyubi_core::rich_text::Rgb;

    use super::{Look, Tokens, to_rgb};

    /// The four built-in themes.
    const LOOKS: [Look; 4] = [
        look(ThemeMode::Light, false),
        look(ThemeMode::Dark, false),
        look(ThemeMode::Light, true),
        look(ThemeMode::Dark, true),
    ];

    const fn look(mode: ThemeMode, high_contrast: bool) -> Look {
        Look {
            mode,
            high_contrast,
        }
    }

    /// WCAG 2.2's contrast ratio of two colours.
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
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// The contrast validator (verification.md §37) finds nothing in
    /// any built-in theme but the text of what is unavailable, which WCAG
    /// asks nothing of (SC 1.4.3) and which the language keeps faint.
    #[test]
    fn the_built_in_themes_have_their_contrast() {
        for look in LOOKS {
            let found = contrast_findings(&Tokens::for_look(look).contrast_colours());
            assert!(
                found.iter().all(|f| f.fore == Token::TextDisabled),
                "{} pairs lack their contrast",
                found.len()
            );
        }
    }

    /// What the validator does not check: every identity colour, grown or
    /// not, as a sender's name on every background a message has, a room's
    /// or a space's name on the rails, the room list, the tabs and the
    /// composer (D116), and text on the filled controls. The core holds an
    /// added colour only to the anchors' floor on the four surfaces (PX-4,
    /// D120); this checks 4.5:1 on all eight backgrounds.
    #[test]
    fn names_and_filled_controls_can_be_read() {
        for look in LOOKS {
            for expand in [false, true] {
                let t = Tokens::with_expansion(look, expand);
                for (at, user) in t.identity.colours.iter().enumerate() {
                    for (on, back) in [
                        ("background", t.background),
                        ("raised", t.surface_raised),
                        ("surface", t.surface),
                        ("overlay", t.overlay),
                        ("selection", t.selection),
                        ("mention", t.mention_highlight),
                        ("own", t.own_message),
                        ("hover", t.hover),
                    ] {
                        assert!(
                            meets(to_rgb(*user), to_rgb(back), Need::Text),
                            "identity colour {at} on {on}, expanded {expand}"
                        );
                    }
                }
            }
            let t = Tokens::for_look(look);
            for (name, fore, back) in [
                ("accent", t.on_accent, t.accent),
                ("mentions", t.on_accent, t.highlight_badge),
                ("unread", t.text, t.unread_badge),
                ("selection", t.text, t.selection),
                ("code", t.text, t.code_background),
                ("danger", t.danger, t.surface),
                ("on danger", t.background, t.danger),
                ("warning", t.warning, t.surface),
                ("success", t.success, t.surface),
            ] {
                assert!(meets(to_rgb(fore), to_rgb(back), Need::Text), "{name}");
            }
        }
    }

    /// The high-contrast themes hold what is read to 7:1 (WCAG 2.2 SC
    /// 1.4.6): every identity colour, grown or not, on every background a
    /// message has, so a sender's name keeps its colour under them
    /// (ui-and-keyboard.md, Hashed colours), and the text tokens where they
    /// are drawn. A control's outline has 4.5:1 on the same backgrounds.
    #[test]
    fn the_high_contrast_themes_hold_text_to_seven() {
        for look in LOOKS.into_iter().filter(|look| look.high_contrast) {
            let t = Tokens::for_look(look);
            let backs = [
                ("background", t.background),
                ("surface", t.surface),
                ("raised", t.surface_raised),
                ("overlay", t.overlay),
                ("selection", t.selection),
                ("mention", t.mention_highlight),
                ("own", t.own_message),
                ("hover", t.hover),
            ];
            let anchors = Tokens::with_expansion(look, false);
            let names = t.identity.colours.iter().chain(&anchors.identity.colours);
            let text = [t.text, t.text_muted, t.link, t.danger, t.warning, t.success];
            for (at, fore) in text.iter().chain(names).enumerate() {
                for (on, back) in backs {
                    let got = ratio(to_rgb(*fore), to_rgb(back));
                    assert!(got >= 7., "{look:?}: colour {at} on {on} has {got:.2}");
                }
            }
            for (on, back) in backs {
                let got = ratio(to_rgb(t.border), to_rgb(back));
                assert!(got >= 4.5, "{look:?}: the border on {on} has {got:.2}");
            }
            for (name, fore, back) in [
                ("accent", t.on_accent, t.accent),
                ("accent as text", t.accent, t.surface),
                ("mentions", t.on_accent, t.highlight_badge),
                ("unread", t.text, t.unread_badge),
                ("code", t.text, t.code_background),
                ("a masked spoiler", t.text, t.spoiler),
                ("hint", t.hint_label_text, t.hint_label_background),
            ] {
                let got = ratio(to_rgb(fore), to_rgb(back));
                assert!(got >= 7., "{look:?}: {name} has {got:.2}");
            }
        }
    }

    /// The built-in themes are the design's: each value of the tokens is
    /// the one its canonical file gives.
    #[test]
    fn the_themes_are_those_of_the_design() {
        for (look, file) in LOOKS.into_iter().zip([
            include_str!("../../../docs/design/themes/kyubi-light.toml"),
            include_str!("../../../docs/design/themes/kyubi-dark.toml"),
            include_str!("../../../docs/design/themes/kyubi-high-contrast-light.toml"),
            include_str!("../../../docs/design/themes/kyubi-high-contrast-dark.toml"),
        ]) {
            let t = Tokens::with_expansion(look, false);
            let value = |name: &str| {
                let line = file
                    .lines()
                    .find(|l| l.split('=').next().is_some_and(|key| key.trim() == name));
                line.and_then(|l| l.split('"').nth(1))
                    .map(str::to_ascii_lowercase)
            };
            for (name, drawn) in [
                ("background", t.background),
                ("surface", t.surface),
                ("surface_raised", t.surface_raised),
                ("overlay", t.overlay),
                ("border", t.border),
                ("divider", t.divider),
                ("text", t.text),
                ("text_muted", t.text_muted),
                ("text_disabled", t.text_disabled),
                ("link", t.link),
                ("code_background", t.code_background),
                ("accent", t.accent),
                ("on_accent", t.on_accent),
                ("focus_ring", t.focus_ring),
                ("selection", t.selection),
                ("hover", t.hover),
                ("danger", t.danger),
                ("warning", t.warning),
                ("success", t.success),
                ("mention_highlight", t.mention_highlight),
                ("unread_badge", t.unread_badge),
                ("highlight_badge", t.highlight_badge),
                ("own_message", t.own_message),
                ("spoiler", t.spoiler),
                ("hint_label_background", t.hint_label_background),
                ("hint_label_text", t.hint_label_text),
            ] {
                let drawn = format!("#{:06x}", super::rgb_hex(to_rgb(drawn)));
                assert_eq!(value(name), Some(drawn), "{look:?}: {name}");
            }
            for colour in &t.identity.colours {
                let drawn = format!("\"#{:06x}\"", super::rgb_hex(to_rgb(*colour)));
                assert!(
                    file.to_ascii_lowercase().contains(&drawn),
                    "{look:?}: the anchor {drawn}"
                );
            }
        }
    }

    /// Unexpanded, the anchors are the palette and a seed takes the nearest
    /// hue (UC-10), and the four themes give every hue the same anchor, so a
    /// person keeps their colour's place across a theme change.
    #[test]
    fn the_anchors_give_a_hue_one_place_in_every_theme() {
        let themes = LOOKS.map(|look| Tokens::with_expansion(look, false));
        for t in &themes {
            assert_eq!((t.identity.colours.len(), t.identity.anchors), (8, 8));
        }
        let place = |t: &Tokens, seed: u64| {
            let colour = t.hashed(seed);
            t.identity.colours.iter().position(|c| *c == colour)
        };
        for seed in 0..360 {
            let [a, others @ ..] = themes.each_ref().map(|t| place(t, seed));
            assert!(a.is_some(), "seed {seed} has no colour");
            assert_eq!(others, [a; 3], "seed {seed}");
        }
    }

    /// Grown, the palettes hold the anchors first and 76 and 80 colours in
    /// all (the specifier's and the auditor's models of the core agreed on
    /// these, 2026-12-20), and every seed's colour lies within 25 degrees of
    /// the hue it asks for: at most 22.7 in `kyubi-light` and 20.6 in
    /// `kyubi-dark` in the auditor's model, so an orange room stays orange in
    /// both themes (D116). The high-contrast themes' own floor of contrast
    /// leaves room for 57 and 64, within 26 degrees.
    #[test]
    fn a_grown_palette_keeps_each_seed_near_its_hue() {
        let expected = [(76, 25.), (80, 25.), (57, 26.), (64, 25.)];
        for (look, (size, within)) in LOOKS.into_iter().zip(expected) {
            let grown = Tokens::for_look(look);
            let anchors = Tokens::with_expansion(look, false);
            assert_eq!(grown.identity.colours.len(), size, "{look:?}");
            assert_eq!(grown.identity.anchors, 8);
            assert_eq!(
                grown.identity.colours.get(..8),
                Some(anchors.identity.colours.as_slice())
            );
            let mut furthest = 0_f32;
            for seed in 0..92_160_u32 {
                let hue = grown.hashed(seed.into()).h * 360.;
                #[expect(clippy::cast_precision_loss, reason = "below 360, exact")]
                let asked = (seed % 360) as f32;
                let apart = (hue - asked).abs();
                furthest = furthest.max(apart.min(360. - apart));
            }
            assert!(
                furthest <= within,
                "{look:?}: a seed's colour is {furthest} degrees from its hue"
            );
        }
    }
}
