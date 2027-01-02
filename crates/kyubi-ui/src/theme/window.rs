// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the window is made of, as `appearance.window` or the theme has it
//! (D884, D1000 to D1002, D1008): what shows through each part of it, the
//! system's accent colour, and the grain on the panels.
//!
//! The core decides which effect is drawn, how opaque each part is wanted,
//! how much of the theme's colour covers it so that text can be read, and how
//! strong a grain may be (`kyubi_core::see_through`).

use std::cell::RefCell;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, Corners, Hsla, IntoElement as _, Pixels, RenderImage, Styled as _,
    Window, WindowBackgroundAppearance, canvas, point, px, size,
};
use image::{Frame, RgbaImage};
use kyubi_core::rich_text::Rgb;
use kyubi_core::see_through::{
    ANYTHING, Behind, Drawn, Effect, Ground, Opacities, Overlays, Transparency, Wanted, Why, cover,
    grain, overlays, panel_opacity, parts, readable_through, seen, why_drawn, window_effect,
};
use kyubi_core::system_looks::Seen;
use kyubi_core::theme_lookup::{Contrast, readable};
use kyubi_settings::groups::{AppearanceWindow, WindowEffect};

use super::{Tokens, drawn, shape, to_rgb};
use crate::os_window::SystemWindow;

/// The side of the tile of grain in device pixels, wide enough that nobody
/// sees it repeat.
const TILE: u32 = 256;

/// How many percent of its colour a menu over a blur has, where nobody says.
const MENU_OVER_BLUR: u8 = 60;

/// A part of the window, for how opaque it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// The window bar and the status bar.
    Bars,
    /// The navigator in a dock beside the centre.
    Navigator,
    /// Every other panel in the centre or in a dock beside it.
    Panel,
    /// A panel in a dock that lies over the centre.
    Over,
}

/// How one part is drawn.
#[derive(Clone, Copy)]
struct Cover {
    /// How many percent of [`Tokens::background`] cover what is behind.
    background: u8,
    /// How many percent of [`Tokens::surface`] do.
    surface: u8,
    /// How strong the grain on the surface is, in percent.
    grain: u8,
}

impl Cover {
    const SOLID: Self = Self {
        background: 100,
        surface: 100,
        grain: 0,
    };
}

/// What the window is made of in the look in use.
#[derive(Clone, Copy)]
pub(crate) struct Made {
    /// What is drawn behind the window.
    effect: Drawn,
    /// Why that is not what was asked for, where it isn't (TW-17).
    why: Why,
    /// Whether Windows draws one colour in its place.
    flat: bool,
    /// The shades of the picture behind everything, where there is one
    /// (D1004).
    picture: Option<Behind>,
    /// How opaque the parts are wanted.
    wanted: Opacities,
    /// The window bar and the status bar.
    bars: Cover,
    /// The navigator in a dock beside the centre.
    navigator: Cover,
    /// Every other panel beside the centre's.
    panel: Cover,
    /// A panel in a dock over the centre, behind which is Kyubi itself.
    over: Cover,
    /// What can be seen where [`Tokens::surface`] is painted, in any part.
    on_surface: Behind,
    /// What can be seen where [`Tokens::background`] is painted.
    on_background: Behind,
    /// What can be seen under a card, in any part and on any other card.
    under_cards: Behind,
    /// How many percent of [`Tokens::surface`] cover the bar under the tab
    /// that is shown.
    tab: u8,
    /// How many percent of [`Tokens::overlay`] cover the blur behind a menu
    /// in a window of its own, where there is one (D1225).
    menu: Option<u8>,
}

impl Made {
    /// A solid window without grain, whose colours are not known yet.
    pub(super) const SOLID: Self = Self {
        effect: Drawn::Solid,
        why: Why::AsAsked,
        flat: false,
        picture: None,
        wanted: Opacities {
            all: 100,
            navigator: None,
            messages: None,
            cards: None,
        },
        bars: Cover::SOLID,
        navigator: Cover::SOLID,
        panel: Cover::SOLID,
        over: Cover::SOLID,
        on_surface: ANYTHING,
        on_background: ANYTHING,
        under_cards: ANYTHING,
        tab: 100,
        menu: None,
    };

    /// Whether anything shows through some part of the window: what is
    /// behind it, or a picture.
    pub(crate) fn is_through(self) -> bool {
        self.effect != Drawn::Solid || self.picture.is_some()
    }

    /// Whether a picture lies behind everything in the window.
    pub(crate) const fn has_picture(self) -> bool {
        self.picture.is_some()
    }

    /// Whether every part is one solid colour, without a grain.
    fn is_plain(self) -> bool {
        let parts = [self.navigator, self.panel, self.over];
        !self.is_through()
            && parts
                .iter()
                .all(|part| part.grain == 0 && part.surface == 100)
    }

    /// Whether nothing shows through `place`.
    pub(crate) const fn is_solid(self, place: Place) -> bool {
        self.cover(place).surface == 100
    }

    /// What can lie behind a colour that something shows through.
    fn behind(self) -> Behind {
        self.picture.unwrap_or(ANYTHING)
    }

    const fn cover(self, place: Place) -> Cover {
        match place {
            Place::Bars => self.bars,
            Place::Navigator => self.navigator,
            Place::Panel => self.panel,
            Place::Over => self.over,
        }
    }

    /// Why the window is not drawn with the effect that was asked for, in
    /// words for the user.
    pub(crate) const fn instead(self) -> Option<&'static str> {
        if self.flat {
            return Some("Windows draws one colour for this while its own transparency is off");
        }
        match (self.why, self.effect) {
            (Why::AsAsked, _) => None,
            (Why::Picture, _) => Some("Not drawn, since a picture lies behind the window"),
            (Why::HighContrast, _) => Some("Not drawn in high contrast"),
            (Why::TransparencyOff, _) => {
                Some("Not drawn, since transparency is off in your system or in Kyubi")
            }
            (Why::NotHere, Drawn::Mica | Drawn::MicaAlt) => {
                Some("This can't be drawn here, so you see Mica")
            }
            (Why::NotHere, Drawn::Blur) => Some("This can't be drawn here, so you see a blur"),
            (Why::NotHere, Drawn::Solid | Drawn::Clear) => {
                Some("This can't be drawn here, so the window is solid")
            }
        }
    }

    /// The window GPUI is asked for.
    pub(crate) const fn window(self) -> WindowBackgroundAppearance {
        match self.effect {
            Drawn::Solid => WindowBackgroundAppearance::Opaque,
            Drawn::Mica => WindowBackgroundAppearance::MicaBackdrop,
            Drawn::MicaAlt => WindowBackgroundAppearance::MicaAltBackdrop,
            Drawn::Blur => WindowBackgroundAppearance::Blurred,
            Drawn::Clear => WindowBackgroundAppearance::Transparent,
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
            Drawn::Mica => (WindowBackgroundAppearance::MicaBackdrop, Backdrop::Mica),
            Drawn::MicaAlt => (WindowBackgroundAppearance::MicaBackdrop, Backdrop::MicaAlt),
            Drawn::Blur => (WindowBackgroundAppearance::MicaBackdrop, Backdrop::Blur),
            Drawn::Clear => (WindowBackgroundAppearance::Transparent, Backdrop::Nothing),
        };
        window.set_background_appearance(drawn);
        let handle = HasWindowHandle::window_handle(window).ok();
        if let Some(RawWindowHandle::Win32(raw)) = handle.map(|handle| handle.as_raw())
            && let Err(error) = kyubi_platform::draw_behind(raw.hwnd.get(), behind, dark)
        {
            let code = error.raw_os_error().unwrap_or(-1);
            tracing::warn!(name: log_events::UI_BACKDROP_REFUSED, code);
        }
    }
}

/// What a window is to be made of.
pub(super) struct Making<'a> {
    /// `appearance.window`.
    pub(super) wanted: &'a AppearanceWindow,
    /// What counts of the system's word on transparency for the effect,
    /// which may be the user's own and not the theme's (D1008, D1220).
    pub(super) effect: Seen,
    /// The same for the opacity of menus (D1133).
    pub(super) menus: Seen,
    /// Whether the accent is the system's whatever the theme has (OW-8).
    pub(super) accent: bool,
    /// What the system says.
    pub(super) system: &'a SystemWindow,
    /// The shades of the picture behind the window, once it is drawn.
    pub(super) picture: Option<Behind>,
}

impl Tokens {
    /// The same colours in a window made as `making` says.
    #[must_use]
    pub(super) fn made_as(mut self, making: &Making<'_>) -> Self {
        let wanted = making.wanted;
        let plain = self.high_contrast && !wanted.in_high_contrast;
        if let Some(accent) = making.system.accent.filter(|_| making.accent) {
            self.take_accent(accent);
        }
        let effect = match wanted.effect {
            WindowEffect::Solid => Effect::Solid,
            WindowEffect::Mica => Effect::Mica,
            WindowEffect::MicaAlt => Effect::MicaAlt,
            WindowEffect::Acrylic => Effect::Acrylic,
            WindowEffect::Vibrancy => Effect::Vibrancy,
            WindowEffect::LiquidGlass => Effect::LiquidGlass,
            WindowEffect::Blur => Effect::Blur,
            WindowEffect::Clear => Effect::Clear,
        };
        let percent = |n: u32| u8::try_from(n).unwrap_or(100);
        let mut made = Made::SOLID;
        made.picture = making.picture.filter(|_| !plain && making.effect.picture);
        let asked = Wanted {
            effect,
            own: making.effect.own,
            in_high_contrast: wanted.in_high_contrast,
        };
        let (high, picture) = (self.high_contrast, made.has_picture());
        let (os, can) = (making.effect.transparency, making.system.can);
        made.effect = window_effect(asked, high, picture, os, can);
        made.why = why_drawn(asked, high, picture, os, can);
        // Windows puts one colour in the place of Mica and Acrylic itself.
        made.flat = cfg!(windows)
            && making.system.transparency == Transparency::Off
            && matches!(made.effect, Drawn::Mica | Drawn::MicaAlt | Drawn::Blur);
        made.wanted = Opacities {
            all: percent(wanted.opacity.get()),
            navigator: wanted.navigator_opacity.get().map(percent),
            messages: wanted.messages_opacity.get().map(percent),
            cards: wanted.cards_opacity.get().map(percent),
        };
        let reading = Reading {
            wanted: wanted.keep_readable,
            need: self.need(),
            inks: [self.text, self.text_muted, self.link, self.danger].map(to_rgb),
            names: self.names(),
        };
        let strength = if plain {
            0
        } else {
            percent(wanted.grain.get())
        };
        let grounds = [self.background, self.surface].map(to_rgb);
        let parts = parts(made.wanted, made.has_picture(), made.is_through());
        let menus = overlays(
            Overlays {
                opacity: wanted.overlays_opacity.get().map(percent),
                own: making.menus.own,
                in_high_contrast: wanted.in_high_contrast,
            },
            self.high_contrast,
            making.menus.transparency,
        );
        let covered = |opacity: u8, behind: Behind| {
            let [background, surface] =
                grounds.map(|colour| reading.cover(colour, opacity, behind));
            let ground = Ground {
                colour: to_rgb(self.surface),
                cover: surface,
                behind,
            };
            Cover {
                background,
                surface,
                grain: reading.grain(ground, strength),
            }
        };
        let behind = made.behind();
        made.bars = covered(parts.bars, behind);
        made.navigator = covered(panel_opacity(parts, true, false, menus), behind);
        made.panel = covered(panel_opacity(parts, false, false, menus), behind);
        // Any message or picture can lie under these two.
        made.over = covered(panel_opacity(parts, false, true, menus), ANYTHING);
        // The blur behind a menu of its own window is no wish of the user's,
        // so what the system says of transparency counts.
        let blurred = Wanted {
            effect: Effect::Acrylic,
            own: false,
            in_high_contrast: wanted.in_high_contrast,
        };
        let lifted = window_effect(blurred, high, false, making.menus.transparency, can);
        made.menu = (lifted == Drawn::Blur).then(|| {
            let opacity = wanted
                .overlays_opacity
                .get()
                .map_or(MENU_OVER_BLUR, percent);
            reading.cover(to_rgb(self.overlay), opacity, ANYTHING)
        });
        self.overlay.a = f32::from(reading.cover(to_rgb(self.overlay), menus, ANYTHING)) / 100.;
        self.made = made.seen_with(grounds);
        self.cover_cards(parts.cards, &reading);
        self
    }

    /// The ground of a menu in a window of its own, and whether the blur
    /// behind it is seen (D1225).
    pub(crate) fn menu_sheet(&self) -> (Hsla, bool) {
        let cover = self.made.menu.unwrap_or(100);
        let a = f32::from(cover) / 100.;
        (Hsla { a, ..self.overlay }, cover < 100)
    }

    /// The contrast that text needs.
    pub(super) const fn need(&self) -> Contrast {
        if self.high_contrast {
            Contrast::Seven
        } else {
            Contrast::FourAndAHalf
        }
    }

    /// The colours of names and of what is told of a message, which lie on
    /// panels and cards beside the text.
    fn names(&self) -> Vec<Rgb> {
        let names = self.identity.colours.iter().copied();
        names
            .chain([self.warning, self.success])
            .map(to_rgb)
            .collect()
    }

    /// Lets what is under them show through the colours that lie on a panel:
    /// fields, cards, code and marked rows, each wanted `opacity` percent
    /// opaque (D1008).
    ///
    /// A card can lie on a panel, in a dialog or on another card, so all of
    /// those colours are among what can be seen under it. What is seen of
    /// one card over another is then between two of them, and among them too.
    fn cover_cards(&mut self, opacity: u8, reading: &Reading) {
        let cards = [
            &mut self.surface_raised,
            &mut self.code_background,
            &mut self.selection,
            &mut self.hover,
            &mut self.mention_highlight,
            &mut self.own_message,
        ];
        let solid = |colour: Hsla| {
            let colour = to_rgb(colour);
            Behind {
                darkest: colour,
                lightest: colour,
            }
        };
        let mut under = both(self.made.on_surface, self.made.on_background);
        let sheet = Ground {
            colour: to_rgb(self.overlay),
            cover: percent_of(self.overlay),
            behind: ANYTHING,
        };
        under = both(under, seen(sheet, 0));
        for card in &cards {
            under = both(under, solid(**card));
        }
        self.made.under_cards = under;
        self.made.tab = reading.cover(to_rgb(self.surface), opacity, under);
        for card in cards {
            card.a = f32::from(reading.cover(to_rgb(*card), opacity, under)) / 100.;
        }
    }

    /// Takes the system's accent colour, as near as it can be read, or
    /// leaves the theme's where it cannot.
    fn take_accent(&mut self, accent: Rgb) {
        let grounds = self.grounds().map(to_rgb);
        // What is no text needs less, but for high contrast (D400).
        let text = self.need();
        let line = if self.high_contrast {
            Contrast::FourAndAHalf
        } else {
            Contrast::Three
        };
        let Some(shown) = readable(accent, &grounds, line) else {
            return;
        };
        let Some(on) = readable(to_rgb(self.on_accent), &[shown], text) else {
            return;
        };
        // One colour of text lies on both, so they stay alike or apart.
        if self.highlight_badge == self.accent {
            self.highlight_badge = drawn(shown);
        } else if readable(on, &[to_rgb(self.highlight_badge)], text) != Some(on) {
            return;
        }
        self.accent = drawn(shown);
        self.focus_ring = drawn(shown);
        self.on_accent = drawn(on);
        if let Some(link) = readable(accent, &grounds, text) {
            self.link = drawn(link);
        }
    }

    /// `ground`, the background or the surface, as `place` is painted in it.
    pub(crate) fn through(&self, place: Place, ground: Hsla) -> Hsla {
        let cover = self.made.cover(place);
        let percent = if ground == self.background {
            cover.background
        } else if ground == self.surface {
            cover.surface
        } else {
            100
        };
        Hsla {
            a: f32::from(percent) / 100.,
            ..ground
        }
    }

    /// The surface as the tab that is shown has it, which lies on its bar as
    /// a card does.
    pub(crate) fn shown_tab(&self) -> Hsla {
        Hsla {
            a: f32::from(self.made.tab) / 100.,
            ..self.surface
        }
    }

    /// The background as it is painted in the gaps between panels, or `None`
    /// where nothing is.
    pub(crate) fn in_gaps(&self) -> Option<Hsla> {
        let made = self.made;
        let percent = parts(made.wanted, made.has_picture(), made.is_through()).gap;
        (percent > 0).then(|| Hsla {
            a: f32::from(percent) / 100.,
            ..self.background
        })
    }

    /// `ink`, or the nearest colour that is read on each of `backs` however
    /// the window is made: whatever shows through one of them, and with the
    /// grain on it. `None` where no colour is.
    pub(crate) fn read_over(&self, ink: Rgb, backs: &[Hsla], need: Contrast) -> Option<Rgb> {
        let over = |colour: &Hsla, cover: u8, behind: Behind| Ground {
            colour: to_rgb(*colour),
            cover,
            behind,
        };
        let mut grounds = Vec::with_capacity(backs.len());
        for back in backs {
            // A menu can let through what a dock in the surface's colour
            // may not, where a colour reads worse on one of the two.
            if self.made.is_plain() && *back != self.overlay {
                grounds.push(over(back, 100, ANYTHING));
                continue;
            }
            if *back == self.surface {
                grounds.push(over(back, 0, self.made.on_surface));
            }
            if *back == self.background {
                grounds.push(over(back, 0, self.made.on_background));
            }
            if *back == self.overlay {
                grounds.push(over(back, percent_of(*back), ANYTHING));
            }
            if ![self.surface, self.background, self.overlay].contains(back) {
                grounds.push(over(back, percent_of(*back), self.made.under_cards));
            }
        }
        readable_through(ink, &grounds, need)
    }

    /// The grain that lies on the surface of `place`, under what is in it, in
    /// an element that lies `at` these corners of its panel.
    pub(crate) fn grain(&self, place: Place, at: Corners<bool>) -> Option<AnyElement> {
        let strength = self.made.cover(place).grain;
        (strength > 0).then(|| {
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| paint_grain(strength, bounds, at, window, cx),
            )
            .absolute()
            .inset_0()
            .into_any_element()
        })
    }
}

/// How opaque `colour` is, in whole percent, which is how opaque it was made.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0..=100 before the cast"
)]
fn percent_of(colour: Hsla) -> u8 {
    (colour.a * 100.).round().clamp(0., 100.) as u8
}

/// What has to be read on the parts of the window.
struct Reading {
    /// `appearance.window.keep_readable`.
    wanted: bool,
    need: Contrast,
    /// What is on every ground (D883).
    inks: [Rgb; 4],
    /// The names of people and what is told of a message. A colour that the
    /// theme itself has too faint is not lost by what shows through, and
    /// would hide all of it.
    names: Vec<Rgb>,
}

impl Reading {
    fn inks_on(&self, ground: Rgb) -> Vec<Rgb> {
        let read = |ink: &Rgb| readable(*ink, &[ground], self.need) == Some(*ink);
        let names = self.names.iter().copied().filter(read);
        self.inks.into_iter().chain(names).collect()
    }

    /// How many percent of `ground` cover `behind`, wanted `opacity`.
    fn cover(&self, ground: Rgb, opacity: u8, behind: Behind) -> u8 {
        if self.wanted && opacity < 100 {
            cover(ground, &self.inks_on(ground), self.need, opacity, behind)
        } else {
            opacity
        }
    }

    /// How strong a grain on `ground` is, wanted `strength` percent.
    fn grain(&self, ground: Ground, strength: u8) -> u8 {
        if self.wanted && strength > 0 {
            grain(ground, &self.inks_on(ground.colour), self.need, strength)
        } else {
            strength
        }
    }
}

/// The shades of `a` and of `b`, and all between them.
fn both(a: Behind, b: Behind) -> Behind {
    let each = |a: Rgb, b: Rgb, of: fn(u8, u8) -> u8| Rgb {
        red: of(a.red, b.red),
        green: of(a.green, b.green),
        blue: of(a.blue, b.blue),
    };
    Behind {
        darkest: each(a.darkest, b.darkest, Ord::min),
        lightest: each(a.lightest, b.lightest, Ord::max),
    }
}

impl Made {
    /// With what can be seen where the background and the surface, `grounds`,
    /// are painted, over all parts of the window. A panel has a grain on its
    /// surface alone.
    fn seen_with(mut self, [background, surface]: [Rgb; 2]) -> Self {
        let beside = self.behind();
        let on = |colour: Rgb, cover: u8, behind: Behind, strength: u8| {
            let ground = Ground {
                colour,
                cover,
                behind,
            };
            seen(ground, strength)
        };
        let panels = [
            (self.navigator, beside),
            (self.panel, beside),
            (self.over, ANYTHING),
        ];
        self.on_surface = panels
            .iter()
            .map(|(part, behind)| on(surface, part.surface, *behind, part.grain))
            .reduce(both)
            .unwrap_or(ANYTHING);
        self.on_background = panels
            .iter()
            .chain([&(self.bars, beside)])
            .map(|(part, behind)| on(background, part.background, *behind, 0))
            .reduce(both)
            .unwrap_or(ANYTHING);
        self
    }
}

thread_local! {
    /// The tiles in use, with their strength: the navigator's and the other
    /// panels' can differ, and that of a dock over the centre.
    static GRAIN: RefCell<Vec<(u8, Arc<RenderImage>)>> = const { RefCell::new(Vec::new()) };
}

/// Lays tiles of grain over `bounds`, pixel for pixel, all in one grid of
/// the window so that two panels never show a seam of their own.
fn paint_grain(
    strength: u8,
    bounds: Bounds<Pixels>,
    at: Corners<bool>,
    window: &mut Window,
    cx: &mut App,
) {
    let tile = GRAIN.with_borrow_mut(|kept| {
        if let Some((_, tile)) = kept.iter().find(|(of, _)| *of == strength) {
            return Arc::clone(tile);
        }
        if kept.len() == 3 {
            let (_, old) = kept.remove(0);
            cx.drop_image(old, Some(window));
        }
        let tile = grain_tile(strength);
        kept.push((strength, Arc::clone(&tile)));
        tile
    });
    // TILE is far below 65,536, so the conversion is exact.
    let side = f32::from(u16::try_from(TILE).unwrap_or(u16::MAX)) / window.scale_factor();
    let first = |from: Pixels| (f32::from(from) / side).floor() * side;
    let round = shape::Corner::InPanel.to_pixels(window.rem_size());
    let corners = at.map(|at| if *at { round } else { px(0.) });
    let mut y = first(bounds.top());
    while y < f32::from(bounds.bottom()) {
        let mut x = first(bounds.left());
        while x < f32::from(bounds.right()) {
            let place = Bounds::new(point(px(x), px(y)), size(px(side), px(side)));
            let tile = Arc::clone(&tile);
            if window
                .paint_image(bounds, place, corners, tile, 0, false)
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
