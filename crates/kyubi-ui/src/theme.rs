// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! kyubi's two built-in themes, `kyubi-light` and `kyubi-dark`, as colour
//! tokens. Which one applies is the core's answer (AP-1); theme files come
//! later ([ui-and-keyboard.md](../../docs/ui-and-keyboard.md#theme-files-and-tokens)).

use gpui::{Hsla, rgb};
use kyubi_core::appearance::ThemeMode;

/// The colours the workspace draws with.
#[derive(Clone)]
pub struct Tokens {
    /// Window background.
    pub bg: Hsla,
    /// Dock background.
    pub dock_bg: Hsla,
    /// Text.
    pub fg: Hsla,
    /// Secondary text.
    pub muted: Hsla,
    /// Group and region borders.
    pub border: Hsla,
    /// The focused group's frame.
    pub accent: Hsla,
    /// The focused group's active tab.
    pub accent_bg: Hsla,
    /// An unfocused group's active tab.
    pub tab_active: Hsla,
    /// A tab bar.
    pub tab_bar: Hsla,
    /// The focused group's tab bar.
    pub tab_bar_focused: Hsla,
    /// Overlay background (palette, which-key).
    pub overlay: Hsla,
    /// The account marker palette, `account_1` to `account_8`: blue,
    /// orange, teal, magenta, green, purple, gold and slate, in palette
    /// order (accounts-and-crypto.md, Account markers). The values are
    /// provisional until a design language is chosen (Q117); each is a
    /// hue GitHub's Primer palette uses for that colour name.
    pub accounts: [Hsla; 8],
}

impl Tokens {
    /// The tokens of the theme for `mode`.
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self {
                bg: rgb(0x00fa_fafa).into(),
                dock_bg: rgb(0x00f0_f0f2).into(),
                fg: rgb(0x001f_2328).into(),
                muted: rgb(0x006e_7781).into(),
                border: rgb(0x00d0_d7de).into(),
                accent: rgb(0x0009_69da).into(),
                accent_bg: rgb(0x00dd_f4ff).into(),
                tab_active: rgb(0x00ea_eef2).into(),
                tab_bar: rgb(0x00f6_f8fa).into(),
                tab_bar_focused: rgb(0x00ee_f4fb).into(),
                overlay: rgb(0x00ff_ffff).into(),
                accounts: [
                    rgb(0x0009_69da).into(),
                    rgb(0x00bc_4c00).into(),
                    rgb(0x001b_7c83).into(),
                    rgb(0x00bf_3989).into(),
                    rgb(0x001a_7f37).into(),
                    rgb(0x0082_50df).into(),
                    rgb(0x009a_6700).into(),
                    rgb(0x0057_606a).into(),
                ],
            },
            ThemeMode::Dark => Self {
                bg: rgb(0x0016_181d).into(),
                dock_bg: rgb(0x001c_1f26).into(),
                fg: rgb(0x00e6_edf3).into(),
                muted: rgb(0x008b_949e).into(),
                border: rgb(0x0030_363d).into(),
                accent: rgb(0x002f_81f7).into(),
                accent_bg: rgb(0x001f_3354).into(),
                tab_active: rgb(0x0026_2c36).into(),
                tab_bar: rgb(0x001c_2128).into(),
                tab_bar_focused: rgb(0x001f_2a3a).into(),
                overlay: rgb(0x0022_272e).into(),
                accounts: [
                    rgb(0x0044_93f8).into(),
                    rgb(0x00f0_883e).into(),
                    rgb(0x0039_c5cf).into(),
                    rgb(0x00db_61a2).into(),
                    rgb(0x003f_b950).into(),
                    rgb(0x00ab_7df8).into(),
                    rgb(0x00d2_9922).into(),
                    rgb(0x008b_949e).into(),
                ],
            },
        }
    }
}
