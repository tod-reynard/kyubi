// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The themes there are: those bundled in the program and the user's own
//! under `<config>/themes/` (D880). It hands their names to the core, which
//! says which theme gives each value (`kyubi_core::theme_lookup`, D881),
//! and gives the colours of one look ([`Colours`]).
//!
//! One library serves the process and lives on the main thread, like the
//! other parts of the look that are one per process (Q424).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use kyubi_core::rich_text::Rgb;
use kyubi_core::theme::{Need, Token as Checked, contrast_findings};
use kyubi_core::theme_lookup::{
    ChainFault, PartOrder, ThemeChain, ThemeEntry, merge_layers, part_order,
};
use kyubi_settings::groups::{Appearance, AppearanceCustom, AppearanceFrom};
use kyubi_settings::read::{Diagnostic, Severity};
use kyubi_settings::schema::FileFormat;
use kyubi_settings::shape::Choice;
use kyubi_settings::theme::{
    self, Colour, Given, Part, ReadTheme, Scheme, SchemeKind, Theme, ThemeIcon, ThemeIcons, Token,
};
use serde_json::Value;

use super::draft::Draft;
use super::{Look, Tokens};
use crate::assets::Icon;

/// The id of Kyubi's own theme, which has every value (D885).
pub const KYUBI: &str = "kyubi";

/// The bundled themes, by id, in the order they are listed in.
const BUNDLED: &[(&str, &str)] = &[
    (KYUBI, include_str!("../../assets/themes/kyubi/theme.toml")),
    (
        "catppuccin",
        include_str!("../../assets/themes/catppuccin/theme.toml"),
    ),
    (
        "gruvbox",
        include_str!("../../assets/themes/gruvbox/theme.toml"),
    ),
    ("nord", include_str!("../../assets/themes/nord/theme.toml")),
    (
        "solarized",
        include_str!("../../assets/themes/solarized/theme.toml"),
    ),
];

/// How many tokens a scheme has.
const TOKENS: usize = Token::ALL.len();
/// How many values the core merges: the tokens, the identity colours,
/// whether they grow, and the three bounds of that.
const KEYS: usize = TOKENS + 5;

/// One value of a theme, as the core merges them: it chooses among them and
/// never looks into one.
#[derive(Clone, Copy)]
enum Paint<'a> {
    One(Colour),
    Several(&'a [Colour]),
    Switch(bool),
    Millionths(u32),
}

/// A theme of the library.
pub struct Kept {
    /// The name of its directory.
    pub id: String,
    /// What it is called: its own name, or its id where it has none.
    pub name: String,
    /// Whether it is the user's own.
    pub own: bool,
    /// Its values. A file that could not be read whole leaves the values it
    /// had when it last could.
    theme: Theme,
    /// The icons it brings.
    icons: Vec<(Icon, ThemeIcon)>,
    /// What is wrong with its file.
    pub mistakes: Vec<Diagnostic>,
    /// What is wrong with its icons.
    icon_mistakes: Vec<String>,
}

/// The themes there are, the user's own first.
pub struct Library {
    themes: Vec<Kept>,
    entries: Vec<ThemeEntry>,
}

/// The colours of one look, whole.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Colours {
    /// By [`Token::ALL`].
    tokens: Vec<Colour>,
    /// The identity palette's anchors.
    pub identity: Vec<Colour>,
    /// Whether that palette may grow from them.
    pub grow: bool,
    /// Its bounds: lightness, chroma and the gap, in millionths of Oklab.
    pub bounds: [u32; 3],
    /// The security marks', which are Kyubi's own theme's `success`,
    /// `warning` and `danger` (D885).
    pub marks: [Colour; 3],
}

/// What is wrong with the way to a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault(pub String);

/// What the settings say about the colours.
pub struct Wish<'a> {
    /// The chosen theme.
    pub theme: &'a str,
    /// The themes the light and the dark colours are taken from.
    pub from: [Option<&'a str>; 2],
    /// The user's own colours.
    pub custom: Option<&'a AppearanceCustom>,
    /// What the theme editor changed, over all of them (D889).
    pub draft: Option<&'a Draft>,
}

impl<'a> Wish<'a> {
    /// What three groups of settings say.
    pub fn of(
        appearance: &'a Appearance,
        from: &'a AppearanceFrom,
        custom: &'a AppearanceCustom,
    ) -> Self {
        Self {
            theme: appearance.theme.as_str(),
            from: [from.light_colours.theme(), from.dark_colours.theme()],
            custom: Some(custom),
            draft: None,
        }
    }

    /// The same with what the theme editor changed.
    #[must_use]
    pub const fn with_draft(self, draft: &'a Draft) -> Self {
        Self {
            draft: Some(draft),
            ..self
        }
    }

    /// Whether the user chose the colour of `token` in a scheme themselves,
    /// in their settings or in the theme editor.
    pub fn sets(&self, kind: SchemeKind, token: Token) -> bool {
        let sets = |scheme: &Scheme| scheme.colours.contains_key(&token);
        self.custom.is_some_and(|c| sets(custom_scheme(c, kind)))
            || self.draft.and_then(|d| d.scheme(kind)).is_some_and(sets)
    }

    /// The theme `id` by itself.
    pub const fn only(id: &'a str) -> Self {
        Self {
            theme: id,
            from: [None; 2],
            custom: None,
            draft: None,
        }
    }
}

/// The user's own colours of a scheme.
const fn custom_scheme(custom: &AppearanceCustom, kind: SchemeKind) -> &Scheme {
    match kind {
        SchemeKind::Light => &custom.light,
        SchemeKind::Dark => &custom.dark,
        SchemeKind::LightHighContrast => &custom.light_high_contrast,
        SchemeKind::DarkHighContrast => &custom.dark_high_contrast,
    }
}

/// The scheme of a look.
pub const fn scheme_of(look: Look) -> SchemeKind {
    use kyubi_core::appearance::ThemeMode::{Dark, Light};
    match (look.mode, look.high_contrast) {
        (Light, false) => SchemeKind::Light,
        (Dark, false) => SchemeKind::Dark,
        (Light, true) => SchemeKind::LightHighContrast,
        (Dark, true) => SchemeKind::DarkHighContrast,
    }
}

/// A scheme's values as a row of the merge.
fn row<'a>(scheme: Option<&'a Scheme>, theme: Option<&'a Theme>) -> Vec<Option<Paint<'a>>> {
    let mut row = Vec::with_capacity(KEYS);
    row.extend(Token::ALL.iter().map(|token| {
        let colour = scheme?.colours.get(token)?;
        Some(Paint::One(*colour))
    }));
    row.push(
        scheme
            .and_then(|s| s.identity.as_deref())
            .map(Paint::Several),
    );
    let growth = theme.map_or_else(Default::default, |t| t.growth);
    row.push(growth.grow.map(Paint::Switch));
    row.extend(
        [growth.lightness_band, growth.chroma_band, growth.gap].map(|n| n.map(Paint::Millionths)),
    );
    row
}

impl Library {
    /// The bundled themes and those of `own`.
    fn of(own: Vec<Kept>) -> Self {
        let bundled = BUNDLED.iter().map(|(id, text)| {
            let ReadTheme { theme, diagnostics } = theme::read_theme(text, FileFormat::Toml);
            Kept::new(
                (*id).to_owned(),
                false,
                theme.unwrap_or_default(),
                diagnostics,
            )
        });
        let themes: Vec<Kept> = own.into_iter().chain(bundled).collect();
        let entries = themes
            .iter()
            .map(|kept| ThemeEntry {
                id: kept.id.clone(),
                own: kept.own,
                extends: kept.theme.extends.clone(),
            })
            .collect();
        Self { themes, entries }
    }

    /// The bundled themes and the user's own under `config`. A file with a
    /// mistake keeps the values it had in `before`, where it had some. One
    /// that never could be read is left out, but for its mistakes.
    pub fn read(config: &Path, before: Option<&Self>) -> Self {
        let own = theme::own_themes(config).unwrap_or_default();
        Self::of(
            own.into_iter()
                .map(|read| {
                    let broken = read.read.has_errors();
                    let last = before
                        .and_then(|b| b.themes.iter().find(|t| t.own && t.id == read.id))
                        .filter(|_| broken);
                    let theme = last.map(|t| t.theme.clone()).or(read.read.theme);
                    Kept::new(
                        read.id,
                        true,
                        theme.unwrap_or_default(),
                        read.read.diagnostics,
                    )
                    .with_icons(read.icons)
                })
                .collect(),
        )
    }

    /// The themes to choose from, by name: one entry for each id, the
    /// user's own where a bundled one has the same.
    pub fn listed(&self) -> Vec<&Kept> {
        let mut listed: Vec<&Kept> = Vec::with_capacity(self.themes.len());
        for theme in &self.themes {
            if listed.iter().all(|other| other.id != theme.id) {
                listed.push(theme);
            }
        }
        listed.sort_by_key(|t| (t.id != KYUBI, t.name.to_lowercase(), t.id.clone()));
        listed
    }

    /// The theme an id in the settings names.
    pub fn named(&self, id: &str) -> Option<&Kept> {
        // The user's own come first in the list, as TK-1 wants it.
        self.themes.iter().find(|t| t.id == id)
    }

    /// Kyubi's own theme.
    fn kyubi(&self) -> Option<&Kept> {
        self.themes.iter().find(|t| !t.own && t.id == KYUBI)
    }

    /// The colours of `look` as `wish` has them, and what is wrong with the
    /// themes it names.
    pub fn colours(&self, wish: &Wish<'_>, look: Look) -> (Colours, Vec<Fault>) {
        use kyubi_core::appearance::ThemeMode;
        let kind = scheme_of(look);
        let from = match look.mode {
            ThemeMode::Light => wish.from[0],
            ThemeMode::Dark => wish.from[1],
        };
        let order = part_order(&self.entries, from, wish.theme, KYUBI);
        let custom = wish.custom.map(|c| custom_scheme(c, kind));
        let themes = order.places.iter().filter_map(|at| self.themes.get(*at));
        let draft = wish.draft.and_then(|draft| draft.scheme(kind));
        let rows: Vec<Vec<Option<Paint<'_>>>> = [row(draft, None), row(custom, None)]
            .into_iter()
            .chain(themes.map(|t| row(t.theme.schemes.get(&kind), Some(&t.theme))))
            .collect();
        let rows: Vec<&[Option<Paint<'_>>]> = rows.iter().map(Vec::as_slice).collect();
        let values = merge_layers(&rows, KEYS);
        let faults = self.faults(wish.theme, from, &order);
        (self.whole(&values, kind), faults)
    }

    /// The settings the themes give (D886), by their keys, each part from
    /// the theme it is taken from, and what is wrong with the themes named.
    pub fn settings(
        &self,
        theme: &str,
        from: &AppearanceFrom,
    ) -> (BTreeMap<&'static str, Value>, Vec<Fault>) {
        let mut settings = BTreeMap::new();
        let mut faults = Vec::new();
        for part in Part::ALL {
            let from = match part {
                Part::Shape => from.shape.theme(),
                Part::Fonts => from.fonts.theme(),
                Part::Icons => from.icons.theme(),
                Part::Window => from.window.theme(),
            };
            let order = part_order(&self.entries, from, theme, KYUBI);
            let given: Vec<&Given> = Given::of(part).collect();
            let rows: Vec<Vec<Option<&Value>>> = order
                .places
                .iter()
                .filter_map(|at| self.themes.get(*at))
                .map(|kept| {
                    let of = |given: &&Given| kept.theme.settings.get(given.key);
                    given.iter().map(of).collect()
                })
                .collect();
            let rows: Vec<&[Option<&Value>]> = rows.iter().map(Vec::as_slice).collect();
            let values = merge_layers(&rows, given.len());
            settings.extend(
                given
                    .iter()
                    .zip(values)
                    .filter_map(|(given, value)| Some((given.key, value?.clone()))),
            );
            faults.extend(self.faults(theme, from, &order));
        }
        (settings, faults)
    }

    /// The icons the themes bring, in the place of the bundled ones.
    pub fn icons(&self, theme: &str, from: &AppearanceFrom) -> Vec<(Icon, &ThemeIcon)> {
        let order = part_order(&self.entries, from.icons.theme(), theme, KYUBI);
        let icons: Vec<Icon> = Icon::themed().map(|(_, icon)| icon).collect();
        let rows: Vec<Vec<Option<&ThemeIcon>>> = order
            .places
            .iter()
            .filter_map(|at| self.themes.get(*at))
            .map(|kept| {
                let of = |icon: &Icon| kept.icons.iter().find(|(theirs, _)| theirs == icon);
                icons.iter().map(|i| of(i).map(|(_, svg)| svg)).collect()
            })
            .collect();
        let rows: Vec<&[Option<&ThemeIcon>]> = rows.iter().map(Vec::as_slice).collect();
        let found = merge_layers(&rows, icons.len());
        icons
            .into_iter()
            .zip(found)
            .filter_map(|(icon, svg)| Some((icon, svg?)))
            .collect()
    }

    /// The merged values as colours. Kyubi's own theme has every one, which
    /// a test holds; a value that is missing all the same is black.
    fn whole(&self, values: &[Option<Paint<'_>>], kind: SchemeKind) -> Colours {
        let black = Colour([0; 3]);
        let value = |at: usize| values.get(at).copied().flatten();
        let bound = |at| match value(at) {
            Some(Paint::Millionths(n)) => n,
            _ => 0,
        };
        let own = self.kyubi().and_then(|t| t.theme.schemes.get(&kind));
        Colours {
            tokens: (0..TOKENS)
                .map(|at| match value(at) {
                    Some(Paint::One(colour)) => colour,
                    _ => black,
                })
                .collect(),
            identity: match value(TOKENS) {
                Some(Paint::Several(colours)) => colours.to_vec(),
                _ => Vec::new(),
            },
            grow: matches!(value(TOKENS + 1), Some(Paint::Switch(true))),
            bounds: [bound(TOKENS + 2), bound(TOKENS + 3), bound(TOKENS + 4)],
            marks: [Token::Success, Token::Warning, Token::Danger].map(|t| {
                own.and_then(|s| s.colours.get(&t))
                    .copied()
                    .unwrap_or(black)
            }),
        }
    }

    /// What is wrong with the chains of an order, in words for the user.
    fn faults(&self, chosen: &str, from: Option<&str>, order: &PartOrder) -> Vec<Fault> {
        let chosen = self.fault(chosen, &order.chosen);
        let from = from
            .zip(order.from.as_ref())
            .and_then(|(id, chain)| self.fault(id, chain));
        let mut faults: Vec<Fault> = from.into_iter().chain(chosen).collect();
        faults.dedup();
        faults
    }

    fn fault(&self, id: &str, chain: &ThemeChain) -> Option<Fault> {
        let fault = chain.fault?;
        let Some(last) = chain.places.last().and_then(|at| self.themes.get(*at)) else {
            return Some(Fault(format!("There is no theme called {id}")));
        };
        let next = last.theme.extends.as_deref().unwrap_or_default();
        let name = &last.name;
        Some(Fault(match fault {
            ChainFault::Missing => {
                format!("The theme {name} extends {next}, and there is no such theme")
            }
            ChainFault::Circle => {
                format!("The theme {name} extends {next}, which extends it in turn")
            }
            ChainFault::TooLong => {
                format!("The theme {name} is the eighth in a row, so {next} is left out")
            }
        }))
    }

    /// What the theme `id` has that is wrong or hard to read, as lines for
    /// the user, the mistakes in its file first.
    pub fn troubles(&self, id: &str) -> Vec<String> {
        let Some(theme) = self.named(id) else {
            return Vec::new();
        };
        let mistakes = theme.mistakes.iter().map(|d| {
            let line = d.start.line;
            match d.severity {
                Severity::Error | Severity::Warning if d.code != "file" => {
                    format!("line {line}: {}", d.message)
                }
                _ => d.message.clone(),
            }
        });
        mistakes
            .chain(theme.icon_mistakes.iter().cloned())
            .chain(self.faint(theme))
            .collect()
    }

    /// The pairs of colours a theme gives too little contrast, scheme by
    /// scheme, for those schemes it sets (BC-1 to BC-5). Text that is
    /// unavailable needs none (WCAG 2.2 SC 1.4.3).
    fn faint(&self, theme: &Kept) -> Vec<String> {
        theme
            .theme
            .schemes
            .keys()
            .flat_map(|kind| {
                let (colours, _) = self.colours(&Wish::only(&theme.id), look_of(*kind));
                let tokens = Tokens::of(&colours, look_of(*kind), false);
                contrast_findings(&tokens.contrast_colours())
                    .into_iter()
                    .filter(|f| f.fore != Checked::TextDisabled)
                    .map(move |f| {
                        let need = match f.need {
                            Need::Text => "4.5",
                            Need::NonText => "3",
                        };
                        let (fore, back) = (checked_name(f.fore), checked_name(f.back));
                        format!("{}: {fore} has less than {need}:1 on {back}", kind.name())
                    })
            })
            .collect()
    }
}

/// The look a scheme is for.
const fn look_of(kind: SchemeKind) -> Look {
    use kyubi_core::appearance::ThemeMode::{Dark, Light};
    let (mode, high_contrast) = match kind {
        SchemeKind::Light => (Light, false),
        SchemeKind::Dark => (Dark, false),
        SchemeKind::LightHighContrast => (Light, true),
        SchemeKind::DarkHighContrast => (Dark, true),
    };
    Look {
        mode,
        high_contrast,
    }
}

impl Kept {
    fn new(id: String, own: bool, theme: Theme, mistakes: Vec<Diagnostic>) -> Self {
        Self {
            name: if theme.name.is_empty() {
                id.clone()
            } else {
                theme.name.clone()
            },
            id,
            own,
            theme,
            icons: Vec::new(),
            mistakes,
            icon_mistakes: Vec::new(),
        }
    }

    /// The theme with the icons beside its file, those Kyubi has a use for.
    fn with_icons(mut self, read: ThemeIcons) -> Self {
        self.icon_mistakes = read.mistakes;
        for (name, theirs) in read.icons {
            if let Some((_, icon)) = Icon::themed().find(|(ours, _)| *ours == name) {
                self.icons.push((icon, theirs));
            } else if Icon::keeps(&name) {
                self.icon_mistakes.push(format!(
                    "icons/{name}.svg: Kyubi keeps its own, since it says whether something is safe"
                ));
            } else {
                self.icon_mistakes
                    .push(format!("icons/{name}.svg: Kyubi has no icon of that name"));
            }
        }
        self
    }

    /// Its values.
    #[cfg(test)]
    pub(super) const fn theme(&self) -> &Theme {
        &self.theme
    }

    /// Whether nothing is wrong with its files.
    pub const fn is_sound(&self) -> bool {
        self.mistakes.is_empty() && self.icon_mistakes.is_empty()
    }

    /// One sentence about it, or who made it.
    pub fn about(&self) -> &str {
        if self.theme.description.is_empty() {
            &self.theme.author
        } else {
            &self.theme.description
        }
    }
}

impl Colours {
    /// The colour of a token.
    pub fn of(&self, token: Token) -> Rgb {
        let at = Token::ALL.iter().position(|t| *t == token);
        at.and_then(|at| self.tokens.get(at))
            .copied()
            .unwrap_or(Colour([0; 3]))
            .into()
    }
}

/// The user's own themes with the bundled ones, and the directory they were
/// read from.
type Loaded = Option<(PathBuf, Rc<Library>)>;

thread_local! {
    static BUNDLED_ALONE: Rc<Library> = Rc::new(Library::of(Vec::new()));
    static LOADED: RefCell<Loaded> = const { RefCell::new(None) };
}

/// The bundled themes alone.
pub fn bundled() -> Rc<Library> {
    BUNDLED_ALONE.with(Rc::clone)
}

/// The process's themes: the bundled ones alone until the user's own have
/// been read.
pub fn library() -> Rc<Library> {
    LOADED.with_borrow(|loaded| {
        loaded
            .as_ref()
            .map_or_else(bundled, |(_, library)| Rc::clone(library))
    })
}

/// The themes under `config` with the bundled ones, read the first time
/// they are asked for.
pub fn of_config(config: &Path) -> Rc<Library> {
    let read = LOADED.with_borrow(|loaded| {
        let (dir, library) = loaded.as_ref()?;
        (dir == config).then(|| Rc::clone(library))
    });
    read.unwrap_or_else(|| load(config))
}

/// Reads the user's own themes under `config`, again if they were read
/// before.
pub fn load(config: &Path) -> Rc<Library> {
    LOADED.with_borrow_mut(|loaded| {
        let before = loaded.as_ref().filter(|(dir, _)| dir == config);
        let read = Rc::new(Library::read(config, before.map(|(_, l)| &**l)));
        *loaded = Some((config.to_path_buf(), Rc::clone(&read)));
        read
    })
}

/// The themes as the choices of the settings `appearance.theme` and
/// `appearance.from.*`, and the fonts as those of `appearance.fonts.*`, with the chosen theme as the first of the latter.
pub(crate) fn choices(key: &str) -> Option<Vec<Choice>> {
    let chosen = match key {
        "appearance.theme" => None,
        "appearance.from.light_colours" | "appearance.from.dark_colours" => Some(Choice {
            value: String::new(),
            label: "The chosen theme".to_owned(),
            description: "Use the theme's own colours.".to_owned(),
        }),
        "appearance.from.shape" | "appearance.from.icons" | "appearance.from.fonts" => {
            Some(Choice {
                value: String::new(),
                label: "The chosen theme".to_owned(),
                description: "Use the theme's own.".to_owned(),
            })
        }
        _ => return super::fonts::choices(key),
    };
    let library = library();
    let themes = library.listed().into_iter().map(|t| Choice {
        value: t.id.clone(),
        label: t.name.clone(),
        description: t.about().to_owned(),
    });
    Some(chosen.into_iter().chain(themes).collect())
}

/// A checked token's name in a theme file.
const fn checked_name(token: Checked) -> &'static str {
    match token {
        Checked::Background => "background",
        Checked::Surface => "surface",
        Checked::SurfaceRaised => "surface_raised",
        Checked::Overlay => "overlay",
        Checked::Text => "text",
        Checked::TextMuted => "text_muted",
        Checked::TextDisabled => "text_disabled",
        Checked::Link => "link",
        Checked::FocusRing => "focus_ring",
        Checked::Border => "border",
        Checked::Accent => "accent",
        Checked::HintLabelText => "hint_label_text",
        Checked::HintLabelBackground => "hint_label_background",
    }
}
