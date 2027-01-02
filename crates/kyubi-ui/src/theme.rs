// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The colours a window is drawn in. Whether the light or the dark scheme
//! of the theme applies is the core's answer (AP-1), and
//! `appearance.contrast` says which of its two (D400). The themes
//! themselves, Kyubi's own among them, are files that [`library`] reads
//! (D880; [ui-and-keyboard.md](../../docs/ui-and-keyboard.md#theme-files-and-tokens)).

use std::sync::{Arc, Mutex, PoisonError};

use gpui::{
    AnyElement, App, Hsla, IntoElement as _, ParentElement as _, Pixels, Rems, Rgba, Styled,
    Window, WindowAppearance, div, px, rems, rgb,
};
use kyubi_core::appearance::{self, AppearanceMode, ContrastSetting, OsAppearance, ThemeMode};
use kyubi_core::identity::{Palette, identity_colour};
use kyubi_core::palette::{Expansion, expand_palette};
use kyubi_core::rich_text::Rgb;
use kyubi_core::see_through::Behind;
use kyubi_core::theme::ThemeColours;
use kyubi_core::theme_lookup::mark_colour;
use kyubi_settings::Setting;
use kyubi_settings::groups::{self, AppearanceFonts};
use kyubi_settings::store::{ContextStack, Role};
use kyubi_settings::theme::{Colour, ThemeFont, Token};

use crate::assets::{Icon, icon};
use crate::os_contrast;
use crate::os_window::{self, SystemWindow};
use crate::settings::SettingsGlobal;

pub(crate) mod behind;
pub(crate) mod brought;
pub mod draft;
pub(crate) mod fonts;
pub mod library;
pub mod live;
pub mod shape;
mod stronger;
pub mod system_colours;
pub mod verdict;
pub(crate) mod window;
mod wishes;

use draft::Draft;
use kyubi_core::system_looks::gives_accent;
use library::{Colours, Fault, KYUBI, Wish};
pub(crate) use shape::{
    BarGround, Corner, FOCUS, FRAME, InCorner, MARK, OUTLINE, PILL, RADIUS_ACCOUNT, RADIUS_CONTROL,
    RADIUS_OVERLAY, RADIUS_PANEL, RADIUS_SMALL, field_frame, line_colour, row_height, spaced,
};
use system_colours::{Asking, of_setting};
pub(crate) use window::Place;
use window::{Made, Making};

/// The size of the workspace's text, a message's body among it, in design
/// pixels.
pub const TEXT: f32 = 13.5;

/// A length the design gives in pixels at the default text size, as a
/// multiple of the text size, so it scales with it, and with the interface
/// zoom (D170). Everything but a hairline is sized by this, never by `px`.
pub const fn scaled(pixels: f32) -> Rems {
    rems(pixels / TEXT_SIZE)
}

/// How wide a page of settings or of facts in a panel gets
/// (`appearance.page_width`, D1260): as wide as the panel, or no wider than
/// the user said, in design pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PageWidth(pub Option<u32>);

/// What a page is drawn with: every part of one that would otherwise run
/// across the panel takes the same width.
pub trait OnPage: Styled + Sized {
    /// No wider than `page` says.
    #[must_use]
    fn on_page(self, page: PageWidth) -> Self {
        self.on_page_with(page, 0.)
    }

    /// The same, for a part that has `beside` design pixels more around what
    /// it holds than the page's other parts do.
    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        reason = "a setting of at most 4000 design pixels"
    )]
    fn on_page_with(self, page: PageWidth, beside: f32) -> Self {
        match page.0 {
            Some(widest) => self.max_w(scaled(widest as f32 + beside)),
            None => self,
        }
    }
}

impl<T: Styled> OnPage for T {}

/// The text size at 100 %, in logical pixels: what [`scaled`] divides by.
const TEXT_SIZE: f32 = 16.;
/// The size of gpui-component's monospace text at 100 %, its own default.
const MONO_SIZE: f32 = 13.;

/// The window's text size where everything is drawn at `percent` of its
/// usual size (D170, D1220).
pub fn text_size(percent: u32) -> Pixels {
    // At most 300, so the conversion is exact.
    let percent = f32::from(u16::try_from(percent).unwrap_or(u16::MAX));
    px(TEXT_SIZE * percent / 100.)
}

/// Which of a theme's four schemes is drawn: light or dark, and whether it
/// is the high-contrast one of the two (D400).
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

/// What a profile's settings say about how its window looks.
#[derive(Default)]
pub(crate) struct Wanted {
    /// `appearance.*`.
    pub(crate) appearance: groups::Appearance,
    /// `appearance.from.*`.
    from: groups::AppearanceFrom,
    /// `appearance.custom.*`.
    custom: groups::AppearanceCustom,
    /// `appearance.shape.*`.
    pub(crate) shape: groups::AppearanceShape,
    /// `appearance.fonts.*`.
    pub(crate) fonts: AppearanceFonts,
    /// `appearance.window.*`.
    pub(crate) window: groups::AppearanceWindow,
    /// `appearance.accessibility.*`.
    accessibility: groups::AppearanceAccessibility,
    /// Whether `appearance.window.effect` is the user's own, a session's or a
    /// policy's, and not the theme's or the default (D1008).
    own_effect: bool,
    /// The same of `appearance.window.overlays_opacity` (D1133).
    own_overlays: bool,
    /// The same of the edges of panels and of cards (WC-6).
    own_edges: shape::OwnEdges,
    /// What the theme editor changed, which is in all of the above but the
    /// colours (D889).
    draft: Draft,
}

impl Wanted {
    /// The settings of the window that shows `profile`, each group its
    /// default where it cannot be read.
    pub(crate) fn of(profile: &str, cx: &App) -> Self {
        Self::drawn(profile, &Draft::default(), cx)
    }

    /// As [`Wanted::of`], with what the theme editor changed over them.
    pub(crate) fn drawn(profile: &str, draft: &Draft, cx: &App) -> Self {
        let context = kyubi_settings::store::Context::Window { profile };
        let settings = cx.try_global::<SettingsGlobal>();
        let Some(stack) = settings.and_then(|s| s.0.stack(&context).ok()) else {
            return Self::default();
        };
        Self {
            appearance: changed(&stack, draft),
            from: stack.group().unwrap_or_default(),
            custom: stack.group().unwrap_or_default(),
            shape: changed(&stack, draft),
            fonts: changed(&stack, draft),
            window: changed(&stack, draft),
            accessibility: stack.group().unwrap_or_default(),
            own_effect: draft.setting(EFFECT).is_none() && is_set(&stack, EFFECT),
            own_overlays: draft.setting(OVERLAYS).is_none() && is_set(&stack, OVERLAYS),
            own_edges: shape::OwnEdges {
                panels: draft.setting(PANEL_EDGES).is_none() && is_set(&stack, PANEL_EDGES),
                cards: draft.setting(CARD_EDGES).is_none() && is_set(&stack, CARD_EDGES),
            },
            draft: draft.clone(),
        }
    }

    /// As [`Wanted::drawn`], after the settings the profile's themes give
    /// took the place of the defaults (D886), and what is wrong with those
    /// themes.
    pub(crate) fn with_theme(profile: &str, draft: &Draft, cx: &mut App) -> (Self, Vec<Fault>) {
        let wanted = Self::drawn(profile, draft, cx);
        if !cx.has_global::<SettingsGlobal>() {
            return (wanted, Vec::new());
        }
        let library = library::of_config(cx.global::<SettingsGlobal>().0.config_dir());
        let (values, faults) = library.settings(wanted.appearance.theme.as_str(), &wanted.from);
        let icons = library.icons(wanted.appearance.theme.as_str(), &wanted.from);
        crate::assets::set_theme_icons(&icons);
        // Observers of the settings hear of a change, and only of one.
        if !cx
            .global::<SettingsGlobal>()
            .0
            .has_theme_values(profile, &values)
        {
            cx.global_mut::<SettingsGlobal>()
                .0
                .set_theme_values(profile, values);
            return (Self::drawn(profile, draft, cx), faults);
        }
        (wanted, faults)
    }

    /// Draws in their shape from now on, and says whether that is another
    /// than before.
    pub(crate) fn draw_shape(&self) -> bool {
        shape::set(&self.shape, self.own_edges)
    }

    /// Has text drawn in the fonts they name from now on, those that a theme
    /// brings among them.
    pub(crate) fn draw_fonts(&self, cx: &App) -> fonts::Set {
        fonts::set(&self.fonts, &self.brought_fonts(cx), cx)
    }

    /// As [`Wanted::draw_fonts`], with Kyubi's own in the place of a
    /// theme's: before the unlock nobody can be asked about them.
    pub(crate) fn draw_fonts_locked(&self, cx: &App) {
        let own = AppearanceFonts::default();
        let mut fonts = self.fonts.clone();
        let [interface, messages, code] = self.brought_fonts(cx);
        if interface.is_some() {
            fonts.interface = own.interface;
        }
        if messages.is_some() {
            fonts.messages = own.messages;
        }
        if code.is_some() {
            fonts.code = own.code;
        }
        fonts::set(&fonts, &[None, None, None], cx);
    }

    /// The font a theme brings for the interface, for messages, and for code,
    /// each with the theme's name.
    fn brought_fonts(&self, cx: &App) -> [Option<(String, ThemeFont)>; 3] {
        let Some(settings) = cx.try_global::<SettingsGlobal>() else {
            return [None, None, None];
        };
        let library = library::of_config(settings.0.config_dir());
        let (theme, from) = (self.appearance.theme.as_str(), self.from.fonts.theme());
        // What means the interface's font is no folder's name there.
        let messages = Some(&self.fonts.messages).filter(|name| !name.is_interface());
        [
            Some(&self.fonts.interface),
            messages,
            Some(&self.fonts.code),
        ]
        .map(|name| library.font(theme, from, name?.as_str()))
    }

    /// The look they ask for in `window`, its colours, and what is wrong with
    /// the themes they name (D880, D881). The user's own themes are read the
    /// first time. While a colour is `moving`, the identity palette is not
    /// grown again. `picture` has the shades of the one behind the window.
    pub(crate) fn colours(
        &self,
        moving: bool,
        picture: Option<Behind>,
        window: &Window,
        cx: &App,
    ) -> (Look, Tokens, Vec<Fault>) {
        let look = Look::wanted(&self.appearance, window, cx);
        let library = cx
            .try_global::<SettingsGlobal>()
            .map_or_else(library::library, |s| library::of_config(s.0.config_dir()));
        let system = os_window::now(cx);
        let wish = self.wish(&system);
        let (colours, faults) = library.colours(&wish, look);
        let growing = match self.appearance.expand_palette {
            true if moving => Growing::Later,
            expand => expand.into(),
        };
        let kind = library::scheme_of(look);
        let own_accent = wish.sets(kind, Token::Accent);
        let tokens = Tokens::of(&colours, look, growing).made_as(&Making {
            wanted: &self.window,
            effect: self.transparency(system.transparency, self.own_effect),
            menus: self.transparency(system.transparency, self.own_overlays),
            accent: gives_accent(
                of_setting(self.appearance.system_colours),
                self.asking(&system).drawn_for(look),
                own_accent,
            ),
            system: &system,
            picture,
        });
        (look, tokens, faults)
    }

    /// The colour of `token` in `look`.
    pub(crate) fn colour(&self, look: Look, token: Token, cx: &App) -> Colour {
        let library = cx
            .try_global::<SettingsGlobal>()
            .map_or_else(library::library, |s| library::of_config(s.0.config_dir()));
        let system = os_window::now(cx);
        library
            .colours(&self.wish(&system), look)
            .0
            .of(token)
            .into()
    }

    /// What they say about the colours, on a system that says `system`.
    fn wish<'a>(&'a self, system: &'a SystemWindow) -> Wish<'a> {
        Wish::of(&self.appearance, &self.from, &self.custom)
            .with_draft(&self.draft)
            .with_system(self.asking(system))
    }

    const fn asking<'a>(&self, os: &'a SystemWindow) -> Asking<'a> {
        Asking {
            os,
            setting: self.appearance.system_colours,
            accent_there_too: self.window.in_high_contrast,
            contrast_theme: self.accessibility.contrast_theme_colours,
        }
    }

    /// The settings that take a part from a theme by name, with that name.
    fn parts(&self) -> [(&'static str, Option<&str>); 6] {
        [
            (
                "appearance.from.light_colours",
                self.from.light_colours.theme(),
            ),
            (
                "appearance.from.dark_colours",
                self.from.dark_colours.theme(),
            ),
            ("appearance.from.shape", self.from.shape.theme()),
            ("appearance.from.fonts", self.from.fonts.theme()),
            ("appearance.from.icons", self.from.icons.theme()),
            ("appearance.from.window", self.from.window.theme()),
        ]
    }

    /// The theme that the part of the setting `key` comes from: the one it
    /// names, or the chosen one.
    pub(crate) fn theme_of(&self, key: &str) -> &str {
        let from = self.parts().into_iter().find(|(part, _)| *part == key);
        from.and_then(|(_, theme)| theme)
            .unwrap_or(self.appearance.theme.as_str())
    }

    /// Whether the setting `key` names a theme.
    pub(crate) fn takes_from_another(&self, key: &str) -> bool {
        self.parts()
            .into_iter()
            .any(|(part, theme)| part == key && theme.is_some())
    }

    /// The settings that take a part from the theme `id`.
    pub(crate) fn taken_from(&self, id: &str) -> impl Iterator<Item = &'static str> {
        let parts = self.parts().into_iter();
        parts.filter_map(move |(key, theme)| (theme == Some(id)).then_some(key))
    }

    /// Whether the user has colours of their own.
    pub(crate) fn has_own_colours(&self) -> bool {
        self.custom != groups::AppearanceCustom::default()
    }

    /// Whether the colours are Kyubi's own theme's and no other's.
    pub(crate) fn is_kyubis(&self) -> bool {
        self.appearance.theme.as_str() == KYUBI && self.from == groups::AppearanceFrom::default()
    }
}

/// `appearance.window.effect`.
pub(crate) const EFFECT: &str = "appearance.window.effect";
/// `appearance.window.overlays_opacity`.
const OVERLAYS: &str = "appearance.window.overlays_opacity";
/// `appearance.shape.panel_borders`.
const PANEL_EDGES: &str = "appearance.shape.panel_borders";
/// `appearance.shape.card_borders`.
const CARD_EDGES: &str = "appearance.shape.card_borders";

/// Whether a file, the session or a policy sets `key` here, and not only a
/// theme or the default.
fn is_set(stack: &ContextStack<'_>, key: &str) -> bool {
    stack.inspect(key).is_ok_and(|report| {
        let sets = |role: &Role| matches!(role, Role::Winner);
        report.layers.iter().any(|layer| sets(&layer.role))
    })
}

/// A group of settings with what the theme editor changed in it.
fn changed<T: Setting>(stack: &ContextStack<'_>, draft: &Draft) -> T {
    if !draft.has_settings() {
        return stack.group().unwrap_or_default();
    }
    T::from_values(&mut |key| {
        let changed = draft.setting(key).cloned();
        changed.or_else(|| Some(stack.get(key).ok()?.value))
    })
    .unwrap_or_default()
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
    /// A quiet count, such as of running tasks.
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
    /// Kyubi's own colours for its security marks, by [`Mark`], before they
    /// are made readable where they are drawn ([`Tokens::mark`]).
    marks: [Rgb; 3],
    /// What the window is made of (D884).
    pub(crate) made: Made,
}

/// A mark about encryption or another person's identity. Its colour is
/// Kyubi's own in every theme, so that no theme can make an unencrypted
/// room look encrypted (D882, D885).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// Encrypted, verified.
    Safe,
    /// Not encrypted, not verified, or something to look at.
    Careful,
    /// Broken: an identity that changed, a message that cannot be trusted.
    Broken,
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

impl Tokens {
    /// The tokens of Kyubi's own theme in `look`, with its identity palette
    /// grown (`appearance.expand_palette`'s default).
    pub fn for_look(look: impl Into<Look>) -> Self {
        Self::with_expansion(look, true)
    }

    /// The tokens of Kyubi's own theme in `look`, with its identity palette
    /// grown from its anchors when `expand` is on.
    pub fn with_expansion(look: impl Into<Look>, expand: bool) -> Self {
        let look = look.into();
        let (colours, _) = library::bundled().colours(&Wish::only(KYUBI), look);
        Self::of(&colours, look, expand)
    }

    /// `colours` as the interface draws them, with the identity palette grown
    /// from its anchors as `growing` says, where the theme allows it.
    pub(crate) fn of(colours: &Colours, look: Look, growing: impl Into<Growing>) -> Self {
        let of = |token| drawn(colours.of(token));
        let mut tokens = Self {
            high_contrast: look.high_contrast,
            background: of(Token::Background),
            surface: of(Token::Surface),
            surface_raised: of(Token::SurfaceRaised),
            overlay: of(Token::Overlay),
            border: of(Token::Border),
            divider: of(Token::Divider),
            text: of(Token::Text),
            text_muted: of(Token::TextMuted),
            text_disabled: of(Token::TextDisabled),
            link: of(Token::Link),
            code_background: of(Token::CodeBackground),
            accent: of(Token::Accent),
            on_accent: of(Token::OnAccent),
            focus_ring: of(Token::FocusRing),
            selection: of(Token::Selection),
            hover: of(Token::Hover),
            danger: of(Token::Danger),
            warning: of(Token::Warning),
            success: of(Token::Success),
            mention_highlight: of(Token::MentionHighlight),
            unread_badge: of(Token::UnreadBadge),
            highlight_badge: of(Token::HighlightBadge),
            own_message: of(Token::OwnMessage),
            spoiler: of(Token::Spoiler),
            hint_label_background: of(Token::HintLabelBackground),
            hint_label_text: of(Token::HintLabelText),
            identity: Arc::new(IdentityPalette::of(Vec::new())),
            marks: colours.marks.map(Rgb::from),
            made: Made::SOLID,
        };
        tokens.identity = grown(colours, growing.into(), &tokens.contrast_colours());
        tokens
    }

    /// The colour a theme file names `token`.
    pub const fn colour(&self, token: Token) -> Hsla {
        match token {
            Token::Background => self.background,
            Token::Surface => self.surface,
            Token::SurfaceRaised => self.surface_raised,
            Token::Overlay => self.overlay,
            Token::Border => self.border,
            Token::Divider => self.divider,
            Token::Text => self.text,
            Token::TextMuted => self.text_muted,
            Token::TextDisabled => self.text_disabled,
            Token::Link => self.link,
            Token::CodeBackground => self.code_background,
            Token::Accent => self.accent,
            Token::OnAccent => self.on_accent,
            Token::FocusRing => self.focus_ring,
            Token::Selection => self.selection,
            Token::Hover => self.hover,
            Token::Danger => self.danger,
            Token::Warning => self.warning,
            Token::Success => self.success,
            Token::MentionHighlight => self.mention_highlight,
            Token::UnreadBadge => self.unread_badge,
            Token::HighlightBadge => self.highlight_badge,
            Token::OwnMessage => self.own_message,
            Token::Spoiler => self.spoiler,
            Token::HintLabelBackground => self.hint_label_background,
            Token::HintLabelText => self.hint_label_text,
        }
    }

    /// The colour of a security mark drawn on `on`, which is opaque: Kyubi's
    /// own, made readable there by the core (TV-10, D885).
    pub fn mark(&self, mark: Mark, on: Hsla) -> Hsla {
        let [safe, careful, broken] = self.marks;
        let own = match mark {
            Mark::Safe => safe,
            Mark::Careful => careful,
            Mark::Broken => broken,
        };
        let ink = mark_colour(own, to_rgb(on), self.high_contrast);
        // Once more where something shows through what it is on.
        let through = self.read_over(ink, &[on], self.need());
        drawn(through.unwrap_or(ink))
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

    /// The colour of a security mark that is drawn on each of `backs`, such
    /// as a row that can be selected or pointed at, and the ground it needs
    /// where no colour can be read on all of them: the first of `backs`.
    pub fn mark_over(&self, mark: Mark, backs: &[Hsla]) -> (Hsla, Option<Hsla>) {
        let first = backs.first().copied().unwrap_or(self.surface);
        let ink = self.mark(mark, first);
        match self.read_over(to_rgb(ink), backs, self.need()) {
            Some(ink) => (drawn(ink), None),
            None => (ink, Some(Hsla { a: 1., ..first })),
        }
    }

    /// The outline of the field that has the keys: `marked` in the focus's own
    /// colour, unless that has no line (D1133), and else as any outline is.
    pub(crate) fn ring(&self, marked: bool) -> Hsla {
        if marked && FOCUS.thick() > px(0.) {
            self.focus_ring
        } else {
            line_colour(self.border)
        }
    }

    /// The surfaces a panel, a card or a sheet has.
    pub const fn grounds(&self) -> [Hsla; 4] {
        [
            self.surface,
            self.background,
            self.surface_raised,
            self.overlay,
        ]
    }

    /// The ground of a button, tab or field under the pointer, on a bar of the
    /// window: the bar with a little of the text's colour. A row's
    /// ([`Self::hover`]) can be all but the bar's own, since a theme picks it
    /// for the lighter surface that lists have (B917). Words on it take
    /// [`Self::text`]; an icon may keep the muted colour.
    pub fn bar_hover(&self) -> Hsla {
        tinted(self.background, self.text, BAR_HOVER)
    }

    /// The surfaces a row of a list or a timeline has.
    pub fn row_grounds(&self) -> [Hsla; 5] {
        [
            if shape::message_cards().is_some() {
                self.surface_raised
            } else {
                self.surface
            },
            self.selection,
            self.hover,
            self.mention_highlight,
            self.own_message,
        ]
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

    fn made(colours: Vec<Rgb>, anchors: usize) -> Self {
        Self {
            colours: colours.iter().copied().map(drawn).collect(),
            anchors,
            palette: Palette::new(colours, anchors),
        }
    }
}

/// Whether the identity palette is grown from its anchors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Growing {
    /// It stays the anchors.
    No,
    /// It is grown.
    Now,
    /// It is grown later, because the surfaces are being changed: until then
    /// the palette of before is drawn. Growing takes about 60 ms, measured
    /// 2026-12-26 in a release build, too long for each step of a slider.
    Later,
}

impl From<bool> for Growing {
    fn from(expand: bool) -> Self {
        if expand { Self::Now } else { Self::No }
    }
}

/// The most identity palettes that are kept: a few themes, each light and
/// dark.
const KEPT_PALETTES: usize = 16;

/// What an identity palette is grown from.
#[derive(Clone, PartialEq, Eq)]
struct Soil {
    anchors: Vec<Colour>,
    bounds: Option<[u32; 3]>,
    surfaces: [[u8; 3]; 4],
}

/// The identity palette the core grows from a theme's anchors on its
/// surfaces, within the theme's bounds, when `growing` says so (PX-1 to
/// PX-8). The growth walks the sRGB grid, so the last few palettes are kept:
/// a change between light and dark or a new view does not pay for it again.
fn grown(colours: &Colours, growing: Growing, theme: &ThemeColours) -> Arc<IdentityPalette> {
    static KEPT: Mutex<Vec<(Soil, Arc<IdentityPalette>)>> = Mutex::new(Vec::new());
    let expand = growing != Growing::No;
    let surfaces = [
        &theme.background,
        &theme.surface,
        &theme.surface_raised,
        &theme.overlay,
    ];
    let soil = Soil {
        anchors: colours.identity.clone(),
        bounds: (colours.grow && expand).then_some(colours.bounds),
        surfaces: surfaces.map(|c| [c.red, c.green, c.blue]),
    };
    {
        let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
        let same = kept.iter().position(|(from, _)| *from == soil);
        let last = (growing == Growing::Later).then(|| kept.len().checked_sub(1));
        if let Some(at) = same.or(last.flatten()) {
            // The one drawn last is the last to go.
            let found = kept.remove(at);
            let palette = Arc::clone(&found.1);
            kept.push(found);
            return palette;
        }
    }
    let [lightness_band, chroma_band, gap] = colours.bounds;
    let bounds = Expansion {
        allowed: colours.grow,
        lightness_band,
        chroma_band,
        gap,
    };
    let anchors: Vec<Rgb> = colours.identity.iter().copied().map(Rgb::from).collect();
    let palette = Arc::new(IdentityPalette::made(
        expand_palette(&anchors, theme, bounds, expand),
        anchors.len(),
    ));
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if kept.len() >= KEPT_PALETTES {
        kept.remove(0);
    }
    kept.push((soil, Arc::clone(&palette)));
    palette
}

/// The icon of a security mark, `size` pixels wide, on whichever of `backs`
/// it is drawn, on a ground of its own where no colour can be read on all.
pub(crate) fn mark_icon(
    t: &Tokens,
    which: Icon,
    size: f32,
    mark: Mark,
    backs: &[Hsla],
) -> AnyElement {
    let (ink, ground) = t.mark_over(mark, backs);
    let mark = icon(which, size).text_color(ink);
    match ground {
        Some(ground) => div()
            .flex_none()
            .p(scaled(1.))
            .rounded(RADIUS_CONTROL)
            .bg(ground)
            .child(mark)
            .into_any_element(),
        None => mark.into_any_element(),
    }
}

/// A colour of the core as it is drawn.
pub(crate) fn drawn(colour: Rgb) -> Hsla {
    Hsla::from(rgb(rgb_hex(colour)))
}

/// `top` at `share` of its strength over the opaque `base`, as one opaque
/// colour: what a mark on a tinted ground is drawn on.
pub fn tinted(base: Hsla, top: Hsla, share: f32) -> Hsla {
    let (base, top): (Rgba, Rgba) = (base.into(), top.into());
    let mix = |b: f32, t: f32| (t - b).mul_add(share, b);
    Hsla::from(Rgba {
        r: mix(base.r, top.r),
        g: mix(base.g, top.g),
        b: mix(base.b, top.b),
        a: 1.,
    })
}

/// How much of the text's colour [`Tokens::bar_hover`] has.
const BAR_HOVER: f32 = 0.08;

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
/// title bar) in `t`, the tokens of a look of `mode`, and kyubi's typefaces,
/// at `zoom` percent.
///
/// The theme's text size is what gpui-component's `Root` gives each window
/// as its `rem` at every frame, so setting it here is what zooms the whole
/// interface (D170).
pub fn apply_to_components(
    t: &Tokens,
    mode: ThemeMode,
    size: u32,
    window: &mut Window,
    cx: &mut App,
) {
    let component_mode = match mode {
        ThemeMode::Light => gpui_component::ThemeMode::Light,
        ThemeMode::Dark => gpui_component::ThemeMode::Dark,
    };
    shape::set_dark(mode == ThemeMode::Dark);
    gpui_component::Theme::change(component_mode, Some(window), cx);
    gpui_component::Theme::update(cx, |theme| {
        theme.font_family = fonts::interface();
        theme.mono_font_family = fonts::code();
        let text = text_size(size);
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
        c.input = line_colour(t.divider);
        c.caret = t.accent;
        c.ring = t.ring(true);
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
        c.title_bar_border = line_colour(t.divider);
        c.scrollbar_thumb = t.faint(t.border, 0.45);
        c.scrollbar_thumb_hover = t.faint(t.border, 0.8);
        c.window_border = t.divider;
        // The library's `Root` paints this over the whole window, below
        // everything of Kyubi's, and nothing would show through it (B913).
        // The workspace paints every ground itself.
        // Set either way, or a ground once clear would stay so.
        let ground = if t.made.is_through() {
            gpui::transparent_black()
        } else {
            t.surface
        };
        theme.tokens.background = gpui_component::ThemeToken::new(t.surface, ground.into());
    });
}

/// Whether look-alike Matrix IDs share a colour more often than chance
/// (D123).
#[cfg(test)]
mod separation_tests;

/// The themes there are, what they have to have, and how they are chosen.
#[cfg(test)]
mod library_tests;

#[cfg(test)]
mod tests {
    use kyubi_core::appearance::ThemeMode;
    use kyubi_core::theme::{Need, Token, contrast_findings, meets};

    use kyubi_core::rich_text::Rgb;

    use super::library::{Wish, bundled};
    use super::{Look, Tokens, to_rgb};

    /// The four schemes of a theme.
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

    /// Each bundled theme in each look, with a function that gives its tokens
    /// with the identity palette grown or not.
    fn every_theme(test: impl Fn(&str, Look, &dyn Fn(bool) -> Tokens)) {
        let library = bundled();
        for theme in library.listed() {
            for look in LOOKS {
                let (colours, faults) = library.colours(&Wish::only(&theme.id), look);
                assert!(faults.is_empty(), "{}", theme.id);
                test(&theme.id, look, &|expand| {
                    Tokens::of(&colours, look, expand)
                });
            }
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

    /// A button on a bar shows that the pointer is on it, in every look of
    /// every bundled theme, and its words or its icon can still be read
    /// (B917).
    #[test]
    fn the_pointer_is_seen_on_the_bars() {
        let bad = std::cell::RefCell::new(Vec::new());
        every_theme(|name, look, tokens| {
            let t = tokens(false);
            let under = to_rgb(t.bar_hover());
            let seen = ratio(to_rgb(t.background), under);
            let words = ratio(to_rgb(t.text), under);
            let icon = ratio(to_rgb(t.text_muted), under);
            let least = if look.high_contrast { 7. } else { 4.5 };
            if seen < 1.1 || words < least || icon < 3. {
                bad.borrow_mut().push(format!(
                    "{name} {look:?}: seen {seen:.2}, words {words:.2}, icon {icon:.2}"
                ));
            }
        });
        assert_eq!(bad.into_inner(), Vec::<String>::new());
    }

    /// The contrast validator (verification.md §37) finds nothing in
    /// any built-in theme but the text of what is unavailable, which WCAG
    /// asks nothing of (SC 1.4.3) and which the language keeps faint.
    #[test]
    fn the_built_in_themes_have_their_contrast() {
        every_theme(|name, look, tokens| {
            let found = contrast_findings(&tokens(false).contrast_colours());
            assert!(
                found.iter().all(|f| f.fore == Token::TextDisabled),
                "{name}, {look:?}: {} pairs lack their contrast",
                found.len()
            );
        });
    }

    /// What the validator does not check: every identity colour, grown or
    /// not, as a sender's name on every background a message has, a room's
    /// or a space's name on the rails, the room list, the tabs and the
    /// composer (D116), and text on the filled controls. The core holds an
    /// added colour only to the anchors' floor on the four surfaces (PX-4,
    /// D120); this checks 4.5:1 on all eight backgrounds.
    #[test]
    fn names_and_filled_controls_can_be_read() {
        every_theme(|theme, look, tokens| {
            for expand in [false, true] {
                let t = tokens(expand);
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
                            "{theme}, {look:?}: identity colour {at} on {on}, expanded {expand}"
                        );
                    }
                }
            }
            let t = tokens(false);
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
                assert!(
                    meets(to_rgb(fore), to_rgb(back), Need::Text),
                    "{theme}, {look:?}: {name}"
                );
            }
        });
    }

    /// The high-contrast themes hold what is read to 7:1 (WCAG 2.2 SC
    /// 1.4.6): every identity colour, grown or not, on every background a
    /// message has, so a sender's name keeps its colour under them
    /// (ui-and-keyboard.md, Hashed colours), and the text tokens where they
    /// are drawn. A control's outline has 4.5:1 on the same backgrounds. A
    /// made scheme (D1003) stands right at the bound by the core's integer
    /// table (HS-7), so a hundredth by the formula is left open.
    #[test]
    fn the_high_contrast_themes_hold_text_to_seven() {
        every_theme(|theme, look, tokens| {
            if !look.high_contrast {
                return;
            }
            let t = tokens(true);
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
            let anchors = tokens(false);
            let names = t.identity.colours.iter().chain(&anchors.identity.colours);
            let text = [t.text, t.text_muted, t.link, t.danger, t.warning, t.success];
            for (at, fore) in text.iter().chain(names).enumerate() {
                for (on, back) in backs {
                    let got = ratio(to_rgb(*fore), to_rgb(back));
                    assert!(
                        got >= 6.99,
                        "{theme}, {look:?}: colour {at} on {on} has {got:.2}"
                    );
                }
            }
            for (on, back) in backs {
                let got = ratio(to_rgb(t.border), to_rgb(back));
                assert!(
                    got >= 4.49,
                    "{theme}, {look:?}: the border on {on} has {got:.2}"
                );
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
                assert!(got >= 6.99, "{theme}, {look:?}: {name} has {got:.2}");
            }
        });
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
