// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the window is made of, as `appearance.window` or the theme has it
//! (D884, D1000 to D1002): what shows through the window bar, the navigator
//! and the status bar, the system's accent colour, and the grain on the
//! panels.
//!
//! The core decides which effect is drawn and how much of the theme's colour
//! covers it (`kyubi_core::see_through`). A grain is, to the core, a colour
//! that shows through its surface too.

use std::cell::RefCell;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, Hsla, IntoElement as _, Pixels, RenderImage, Styled as _, Window,
    WindowBackgroundAppearance, canvas, point, px, size,
};
use image::{Frame, RgbaImage};
use kyubi_core::rich_text::Rgb;
use kyubi_core::see_through::{
    ANYTHING, Behind, Drawn, Effect, Ground, cover, readable_through, window_effect,
};
use kyubi_core::theme_lookup::{Contrast, readable};
use kyubi_settings::groups::{AppearanceWindow, WindowEffect};

use super::{Tokens, drawn, to_rgb};
use crate::os_window::SystemWindow;

/// The side of the tile of grain in device pixels, wide enough that nobody
/// sees it repeat.
const TILE: u32 = 256;

/// What the window is made of in the look in use.
#[derive(Clone, Copy)]
pub(crate) struct Made {
    /// What is drawn behind the window.
    effect: Drawn,
    /// How many percent of [`Tokens::background`] cover it.
    background: u8,
    /// How many percent of [`Tokens::surface`] cover it.
    surface: u8,
    /// How strong the grain on the panels is, in percent.
    grain: u8,
    /// The shades of the picture behind everything, where there is one
    /// (D1004).
    picture: Option<Behind>,
}

impl Made {
    /// A solid window without grain.
    pub(super) const SOLID: Self = Self {
        effect: Drawn::Solid,
        background: 100,
        surface: 100,
        grain: 0,
        picture: None,
    };

    /// Whether anything shows through the window's own parts: what is behind
    /// it, or a picture.
    pub(crate) fn is_through(self) -> bool {
        self.effect != Drawn::Solid || self.picture.is_some()
    }

    /// Whether a picture lies behind everything in the window.
    pub(crate) const fn has_picture(self) -> bool {
        self.picture.is_some()
    }

    /// What can lie behind a colour that something shows through.
    fn behind(self) -> Behind {
        self.picture.unwrap_or(ANYTHING)
    }

    /// The window GPUI is asked for.
    pub(crate) const fn window(self) -> WindowBackgroundAppearance {
        match self.effect {
            Drawn::Solid => WindowBackgroundAppearance::Opaque,
            Drawn::Wallpaper => WindowBackgroundAppearance::MicaBackdrop,
            Drawn::Blur => WindowBackgroundAppearance::Blurred,
        }
    }

    /// Has `window` drawn so, in its dark or its light form.
    #[cfg(windows)]
    pub(crate) fn draw(self, window: &mut Window, dark: bool) {
        if kyubi_platform::draws_behind() {
            backdrop::draw(self.effect, window, dark);
        } else {
            window.set_background_appearance(self.window());
        }
    }

    /// Has `window` drawn so. The system knows whether it is dark or light.
    #[cfg(not(windows))]
    pub(crate) fn draw(self, window: &mut Window, _dark: bool) {
        window.set_background_appearance(self.window());
    }
}

/// What lies behind a window on Windows 11, which GPUI 0.3.0 asks for in a
/// way that shows black (B915).
#[cfg(windows)]
mod backdrop {
    use gpui::{Window, WindowBackgroundAppearance};
    use kyubi_core::see_through::Drawn;
    use kyubi_matrix::log_events;
    use kyubi_platform::Backdrop;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    pub(super) fn draw(effect: Drawn, window: &mut Window, dark: bool) {
        // GPUI then draws see-through pixels, and sets nothing that
        // `draw_behind` doesn't set again.
        let (drawn, behind) = match effect {
            Drawn::Solid => (WindowBackgroundAppearance::Opaque, Backdrop::Nothing),
            Drawn::Wallpaper => (
                WindowBackgroundAppearance::MicaBackdrop,
                Backdrop::Wallpaper,
            ),
            Drawn::Blur => (WindowBackgroundAppearance::MicaBackdrop, Backdrop::Blur),
        };
        window.set_background_appearance(drawn);
        let handle = HasWindowHandle::window_handle(window).ok();
        if let Some(RawWindowHandle::Win32(raw)) = handle.map(|handle| handle.as_raw())
            && kyubi_platform::draw_behind(raw.hwnd.get(), behind, dark).is_err()
        {
            tracing::warn!(name: log_events::UI_BACKDROP_REFUSED, "nothing is drawn behind the window");
        }
    }
}

impl Tokens {
    /// The same colours in a window made as `wanted` says, on a system that
    /// says `system`. `own_accent` is whether the user chose an accent
    /// colour themselves, which the system's never replaces.
    #[must_use]
    pub(super) fn made_as(
        mut self,
        wanted: &AppearanceWindow,
        own_accent: bool,
        system: SystemWindow,
        picture: Option<Behind>,
    ) -> Self {
        if let Some(accent) = system
            .accent
            .filter(|_| wanted.system_accent && !own_accent && !self.high_contrast)
        {
            self.take_accent(accent);
        }
        let effect = match wanted.effect {
            WindowEffect::Solid => Effect::Solid,
            WindowEffect::Wallpaper => Effect::Wallpaper,
            WindowEffect::Blur => Effect::Blur,
            WindowEffect::Glass => Effect::Glass,
        };
        let picture = picture.filter(|_| !self.high_contrast);
        let effect = window_effect(
            effect,
            self.high_contrast,
            picture.is_some(),
            system.transparency,
            system.can,
        );
        // Every ground's inks (D883): what has to be read on it.
        let inks = [self.text, self.text_muted, self.link, self.danger].map(to_rgb);
        let covers = |ground: Hsla, opacity: u32, behind: Behind| {
            let opacity = u8::try_from(opacity).unwrap_or(100);
            if !wanted.keep_readable {
                return opacity;
            }
            let ground = to_rgb(ground);
            let mut inks = inks.to_vec();
            if picture.is_some() {
                // Messages lie on it too, with names and what is told of
                // them. A colour that the theme itself has too faint is not
                // lost by the picture, and would hide all of it.
                let names = self.identity.colours.iter().copied();
                let more = names.chain([self.warning, self.success]).map(to_rgb);
                let need = Contrast::FourAndAHalf;
                inks.extend(more.filter(|ink| readable(*ink, &[ground], need) == Some(*ink)));
            }
            cover(ground, &inks, Contrast::FourAndAHalf, opacity, behind)
        };
        let mut made = Made::SOLID;
        made.effect = effect;
        made.picture = picture;
        if made.is_through() {
            let opacity = wanted.opacity.get();
            made.background = covers(self.background, opacity, made.behind());
            made.surface = covers(self.surface, opacity, made.behind());
        }
        let grain = wanted.grain.get();
        if grain > 0 && !self.high_contrast && picture.is_none() {
            made.grain = 100 - covers(self.surface, 100_u32.saturating_sub(grain), ANYTHING);
        }
        self.made = made;
        self
    }

    /// Takes the system's accent colour, as near as it can be read, or
    /// leaves the theme's where it cannot.
    fn take_accent(&mut self, accent: Rgb) {
        let grounds = self.grounds().map(to_rgb);
        let Some(shown) = readable(accent, &grounds, Contrast::Three) else {
            return;
        };
        let Some(on) = readable(to_rgb(self.on_accent), &[shown], Contrast::FourAndAHalf) else {
            return;
        };
        // One colour of text lies on both, so they stay alike or apart.
        if self.highlight_badge == self.accent {
            self.highlight_badge = drawn(shown);
        } else if readable(on, &[to_rgb(self.highlight_badge)], Contrast::FourAndAHalf) != Some(on)
        {
            return;
        }
        self.accent = drawn(shown);
        self.focus_ring = drawn(shown);
        self.on_accent = drawn(on);
        if let Some(link) = readable(accent, &grounds, Contrast::FourAndAHalf) {
            self.link = drawn(link);
        }
    }

    /// `ground`, the background or the surface, as a part of the window is
    /// painted that something shows through.
    pub(crate) fn through(&self, ground: Hsla) -> Hsla {
        Hsla {
            a: f32::from(self.cover_of(ground)) / 100.,
            ..ground
        }
    }

    /// How much of `ground` covers what shows through it.
    fn cover_of(&self, ground: Hsla) -> u8 {
        if ground == self.background {
            self.made.background
        } else if ground == self.surface {
            self.made.surface
        } else {
            100
        }
    }

    /// `ink`, or the nearest colour that is read on each of `backs` however
    /// the window is made: whatever shows through one of them, and with the
    /// grain on it. `None` where no colour is.
    pub(super) fn read_over(&self, ink: Rgb, backs: &[Hsla], need: Contrast) -> Option<Rgb> {
        let ground = |back: &Hsla| Ground {
            colour: to_rgb(*back),
            cover: if *back == self.surface {
                self.cover_of(*back).min(100 - self.made.grain)
            } else {
                self.cover_of(*back)
            },
            behind: self.made.behind(),
        };
        let grounds: Vec<Ground> = backs.iter().map(ground).collect();
        readable_through(ink, &grounds, need)
    }

    /// The grain that lies on a panel's surface, under what is in it.
    pub(crate) fn grain(&self) -> Option<AnyElement> {
        let strength = self.made.grain;
        (strength > 0).then(|| {
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| paint_grain(strength, bounds, window, cx),
            )
            .absolute()
            .inset_0()
            .into_any_element()
        })
    }
}

thread_local! {
    /// The tile in use, with its strength.
    static GRAIN: RefCell<Option<(u8, Arc<RenderImage>)>> = const { RefCell::new(None) };
}

/// Lays tiles of grain over `bounds`, pixel for pixel, all in one grid of
/// the window so that two panels never show a seam of their own.
fn paint_grain(strength: u8, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let kept = GRAIN.take();
    let (tile, old) = match kept {
        Some((of, tile)) if of == strength => (tile, None),
        other => (grain_tile(strength), other),
    };
    GRAIN.set(Some((strength, Arc::clone(&tile))));
    if let Some((_, old)) = old {
        cx.drop_image(old, Some(window));
    }
    // TILE is far below 65,536, so the conversion is exact.
    let side = f32::from(u16::try_from(TILE).unwrap_or(u16::MAX)) / window.scale_factor();
    let first = |from: Pixels| (f32::from(from) / side).floor() * side;
    let mut y = first(bounds.top());
    while y < f32::from(bounds.bottom()) {
        let mut x = first(bounds.left());
        while x < f32::from(bounds.right()) {
            let at = Bounds::new(point(px(x), px(y)), size(px(side), px(side)));
            let tile = Arc::clone(&tile);
            let square = gpui::Corners::default();
            if window
                .paint_image(bounds, at, square, tile, 0, false)
                .is_err()
            {
                // The surface stays plain.
                return;
            }
            x += side;
        }
        y += side;
    }
}

/// A tile of black and white specks, none stronger than `strength` percent.
fn grain_tile(strength: u8) -> Arc<RenderImage> {
    // xorshift32 (Marsaglia, 2003), with one seed: the same grain each time.
    let mut state = 0x9e37_79b9_u32;
    let most = u32::from(strength) * 255 / 100;
    let tile = RgbaImage::from_fn(TILE, TILE, |_, _| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        let ink = if state & 1 == 0 { 0 } else { 255 };
        // At most `most`, which is at most 255.
        let alpha = u8::try_from((state >> 8) % (most + 1)).unwrap_or(0);
        image::Rgba([ink, ink, ink, alpha])
    });
    Arc::new(RenderImage::new(vec![Frame::new(tile)]))
}
