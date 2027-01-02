// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The themes there are: those bundled in the program and the user's own
//! under `<config>/themes/` (D880). It hands their names to the core, which
//! says which theme gives each value (`kyubi_core::theme_lookup`, D881, and
//! `kyubi_core::theme_parts`, D1210), and gives the colours of one look ([`Colours`]).
//!
//! One library serves the process and lives on the main thread, like the
//! other parts of the look that are one per process (Q424).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use kyubi_core::appearance::ThemeMode;
use kyubi_core::rich_text::Rgb;
use kyubi_core::system_looks::{Desktop, tables_for};
use kyubi_core::theme::{Need, Token as Checked, contrast_findings};
use kyubi_core::theme_lookup::{ChainFault, ThemeChain, ThemeEntry, merge_layers, theme_chain};
use kyubi_core::theme_parts::{Givers, TakeFault, TakeStop, part_givers};
use kyubi_settings::groups::{Appearance, AppearanceCustom, AppearanceFrom};
use kyubi_settings::read::{Diagnostic, Severity};
use kyubi_settings::schema::FileFormat;
use kyubi_settings::shape::Choice;
use kyubi_settings::theme::{
    self, Change, Colour, Given, Part, Platform, ReadTheme, Scheme, SchemeKind, Taken, Theme,
    ThemeFont, ThemeIcon, ThemeIcons, Token,
};
use serde_json::Value;

use super::draft::Draft;
use super::stronger::stronger;
use super::system_colours::{self, Asking, Origin};
use super::{Look, Tokens};
use crate::assets::Icon;
use crate::os_window;

/// The id of Kyubi's own theme, which has every value (D885).
pub const KYUBI: &str = "kyubi";

/// Themes by the names of their directories, with their files.
macro_rules! bundled {
    ($($id:literal),* $(,)?) => {
        &[$(($id, include_str!(concat!("../../assets/themes/", $id, "/theme.toml")))),*]
    };
}

/// The bundled themes, by id. Kyubi's is first.
const BUNDLED: &[(&str, &str)] = bundled![
    "kyubi",
    "adwaita",
    "aizome",
    "breeze",
    "catppuccin",
    "clear-sight",
    "dracula",
    "dusk",
    "floating-cards",
    "fluent",
    "gruvbox",
    "iron-98",
    "macos",
    "nord",
    "rose-pine",
    "solarized",
    "sumi",
    "system",
    "terminal",
    "tideline",
    "tokyo-night",
    "trine",
    "washi",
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
    One(Colour, Origin),
    Several(&'a [Colour]),
    Switch(bool),
    Millionths(u32),
}

/// A theme of the library.
#[derive(Clone, PartialEq)]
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
    /// The fonts it brings.
    fonts: Vec<ThemeFont>,
    /// What is wrong with its file.
    pub mistakes: Vec<Diagnostic>,
    /// What is wrong with its icons and its picture.
    file_mistakes: Vec<String>,
}

/// The themes there are, the user's own first.
pub struct Library {
    /// The tables `[platform.*]` of a theme that count here, in their order
    /// (OW-6).
    here: Vec<Platform>,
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

/// The faults in their order, each said once.
pub fn each_once(faults: impl IntoIterator<Item = Fault>) -> Vec<Fault> {
    let mut once = Vec::new();
    for fault in faults {
        if !once.contains(&fault) {
            once.push(fault);
        }
    }
    once
}

/// What the settings say about the themes.
pub struct Wish<'a> {
    /// The chosen theme.
    pub theme: &'a str,
    /// The themes the user takes parts from.
    pub from: Option<&'a AppearanceFrom>,
    /// The user's own colours.
    pub custom: Option<&'a AppearanceCustom>,
    /// What the theme editor changed, over all of them (D889).
    pub draft: Option<&'a Draft>,
    /// The system's own colours and when they count (D1221). Without them
    /// each colour is as a theme has it for systems that have none.
    pub system: Option<Asking<'a>>,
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
            from: Some(from),
            custom: Some(custom),
            draft: None,
            system: None,
        }
    }

    /// The same with the system's colours.
    #[must_use]
    pub const fn with_system(self, system: Asking<'a>) -> Self {
        Self {
            system: Some(system),
            ..self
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
        let sets = |scheme: &Scheme| scheme.sets(token);
        self.custom.is_some_and(|c| sets(custom_scheme(c, kind)))
            || self.draft.and_then(|d| d.scheme(kind)).is_some_and(sets)
    }

    /// The theme `id` by itself.
    pub const fn only(id: &'a str) -> Self {
        Self {
            theme: id,
            from: None,
            custom: None,
            draft: None,
            system: None,
        }
    }
}

/// What of a theme a part is asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Of {
    /// The values its file gives.
    Values,
    /// The files it brings, which no change in the theme editor drops.
    Files,
}

/// The themes that give a part, the first of them first, and what is wrong
/// with the way to them.
struct Order<'a> {
    themes: Vec<&'a Kept>,
    faults: Vec<Fault>,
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

/// The ordinary scheme beside a high-contrast one.
const fn ordinary(kind: SchemeKind) -> Option<SchemeKind> {
    match kind {
        SchemeKind::Light | SchemeKind::Dark => None,
        SchemeKind::LightHighContrast => Some(SchemeKind::Light),
        SchemeKind::DarkHighContrast => Some(SchemeKind::Dark),
    }
}

/// The scheme of a look.
pub const fn scheme_of(look: Look) -> SchemeKind {
    use ThemeMode::{Dark, Light};
    match (look.mode, look.high_contrast) {
        (Light, false) => SchemeKind::Light,
        (Dark, false) => SchemeKind::Dark,
        (Light, true) => SchemeKind::LightHighContrast,
        (Dark, true) => SchemeKind::DarkHighContrast,
    }
}

/// Where the system's colours are looked up, for one look.
type Asked<'a> = Option<(Asking<'a>, Look)>;

/// A scheme's values as a row of the merge. Those written out are of
/// `origin`.
fn row<'a>(
    scheme: Option<&'a Scheme>,
    theme: Option<&'a Theme>,
    origin: Origin,
    asked: Asked<'_>,
) -> Vec<Option<Paint<'a>>> {
    let mut row = Vec::with_capacity(KEYS);
    row.extend(Token::ALL.iter().map(|token| {
        let scheme = scheme?;
        if let Some(colour) = scheme.colours.get(token) {
            return Some(Paint::One(*colour, origin));
        }
        let recipe = scheme.recipes.get(token)?;
        let (colour, taken) = system_colours::made(recipe, asked)?;
        Some(Paint::One(colour, taken.unwrap_or(origin)))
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

/// The first that is given of each value.
fn merged<'a>(rows: &[Vec<Option<Paint<'a>>>]) -> Vec<Option<Paint<'a>>> {
    let rows: Vec<&[Option<Paint<'a>>]> = rows.iter().map(Vec::as_slice).collect();
    merge_layers(&rows, KEYS)
}

impl Library {
    /// The bundled themes and those of `own`.
    fn of(own: Vec<Kept>) -> Self {
        Self::on(os_window::desktop(), own)
    }

    /// The same on a desktop.
    fn on(desktop: Desktop, own: Vec<Kept>) -> Self {
        let tables = tables_for(desktop).into_iter();
        let here: Vec<Platform> = tables.map(Platform::from).collect();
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
                extends: kept.extends(&here).map(str::to_owned),
            })
            .collect();
        Self {
            here,
            themes,
            entries,
        }
    }

    /// The tables of a theme that count here.
    pub fn here(&self) -> &[Platform] {
        &self.here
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
                    .with_fonts(read.fonts)
                    .with_mistake(read.picture_mistake)
                })
                .collect(),
        )
    }

    /// The user's own themes.
    fn own(&self) -> impl Iterator<Item = &Kept> {
        self.themes.iter().filter(|theme| theme.own)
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
        // The user's own come first in the list, as TV-1 wants it.
        self.themes.iter().find(|t| t.id == id)
    }

    /// Kyubi's own theme.
    fn kyubi(&self) -> Option<&Kept> {
        self.themes.iter().find(|t| t.is_kyubis())
    }

    /// What each theme says about where `taken` comes from (TX-1).
    fn says(&self, taken: Taken) -> Vec<Option<&str>> {
        let themes = self.themes.iter();
        themes
            .map(|kept| kept.theme.from.get(&taken).map(String::as_str))
            .collect()
    }

    /// The themes that give a part, as `wish` has it. Kyubi's own has every
    /// value, if only as the setting's default, so none after it counts.
    ///
    /// What the theme editor takes from another theme is drawn as it will be
    /// once it is saved: the chosen theme says it, and has none of the values
    /// left that the other one sets ([`Library::taking`]).
    fn order(&self, wish: &Wish<'_>, taken: Taken, of: Of) -> Order<'_> {
        let mut says = self.says(taken);
        let drafted = wish.draft.and_then(|draft| draft.take(taken));
        let chosen = self.themes.iter().position(|kept| kept.id == wish.theme);
        if let (Some(id), Some(says)) = (drafted, chosen.and_then(|at| says.get_mut(at))) {
            *says = Some(id);
        }
        let from = match drafted {
            Some(id) => Some(id).filter(|id| of == Of::Values && !id.is_empty()),
            None => wish.from.and_then(|from| from.theme(taken)),
        };
        let givers = part_givers(&self.entries, &says, from, wish.theme, KYUBI);
        let users = from.zip(givers.from.as_ref());
        let users = users.map_or_else(Vec::new, |(id, givers)| self.faults(taken, id, givers));
        let chosens = self.faults(taken, wish.theme, &givers.chosen);
        Order {
            themes: self.up_to_kyubis(&givers.places),
            faults: each_once(users.into_iter().chain(chosens)),
        }
    }

    /// The themes at `places`, up to Kyubi's own.
    fn up_to_kyubis(&self, places: &[usize]) -> Vec<&Kept> {
        let mut themes: Vec<&Kept> = places
            .iter()
            .filter_map(|at| self.themes.get(*at))
            .collect();
        if let Some(at) = themes.iter().position(|kept| kept.is_kyubis()) {
            themes.truncate(at + 1);
        }
        themes
    }

    /// The colours of `look` as `wish` has them, and what is wrong with the
    /// themes it names.
    pub fn colours(&self, wish: &Wish<'_>, look: Look) -> (Colours, Vec<Fault>) {
        let kind = scheme_of(look);
        let Order { themes, faults } = self.order(wish, Taken::of_scheme(kind), Of::Values);
        let custom = wish.custom.map(|c| custom_scheme(c, kind));
        let draft = wish.draft.and_then(|draft| draft.scheme(kind));
        let asked = wish.system.map(|system| (system, look));
        let mut drawn = self.drawn(&themes, [draft, custom], kind, look.mode, asked);
        if drawn.1.iter().any(|origin| origin.is_systems()) {
            let plain = || {
                self.drawn(&themes, [draft, custom], kind, look.mode, None)
                    .0
            };
            drawn.0 = system_colours::settled(&drawn.0, &drawn.1, look, plain);
        }
        (drawn.0, faults)
    }

    /// The colours of `themes` under `own`, the user's, and where each token's
    /// is from.
    fn drawn(
        &self,
        themes: &[&Kept],
        own: [Option<&Scheme>; 2],
        kind: SchemeKind,
        mode: ThemeMode,
        asked: Asked<'_>,
    ) -> (Colours, Vec<Origin>) {
        let made = self.made(themes, kind, mode, asked);
        // The made scheme lies over Kyubi's own theme and under all others.
        let (kyubis, others): (Vec<&Kept>, Vec<&Kept>) = themes.iter().partition(|t| t.is_kyubis());
        let mut rows: Vec<_> = own
            .into_iter()
            .map(|scheme| row(scheme, None, Origin::Own, asked))
            .collect();
        rows.extend(others.iter().flat_map(|t| t.rows(kind, &self.here, asked)));
        // Names that have no more than their contrast leave no room to grow
        // others from them that have it on every ground.
        let names = |row: &Vec<Option<Paint<'_>>>| matches!(row.get(TOKENS), Some(Some(_)));
        let grow = made.is_none() || rows.iter().any(names);
        let made = made.as_ref();
        rows.extend(made.map(|scheme| row(Some(scheme), None, Origin::Theme, None)));
        rows.extend(kyubis.iter().flat_map(|t| t.rows(kind, &self.here, asked)));
        let values = merged(&rows);
        let mut colours = self.whole(&values, kind);
        colours.grow &= grow;
        let origin = |value: &Option<Paint<'_>>| match value {
            Some(Paint::One(_, origin)) => *origin,
            _ => Origin::Theme,
        };
        (colours, values.iter().take(TOKENS).map(origin).collect())
    }

    /// The high-contrast scheme `kind`, made from the whole ordinary one of
    /// `themes` where one of them other than Kyubi's sets that (D1003).
    fn made(
        &self,
        themes: &[&Kept],
        kind: SchemeKind,
        mode: ThemeMode,
        asked: Asked<'_>,
    ) -> Option<Scheme> {
        let from = ordinary(kind)?;
        let sets = |theme: &Kept| theme.schemes(from, &self.here).any(|s| !s.is_empty());
        if !themes.iter().any(|t| !t.is_kyubis() && sets(t)) {
            return None;
        }
        let rows = themes.iter().flat_map(|t| t.rows(from, &self.here, asked));
        let rows: Vec<_> = rows.collect();
        Some(stronger(&self.whole(&merged(&rows), from), mode))
    }

    /// The settings the themes give (D886), by their keys, each part from
    /// the themes that `wish` takes it from, and what is wrong with those.
    pub fn settings(&self, wish: &Wish<'_>) -> (BTreeMap<&'static str, Value>, Vec<Fault>) {
        let mut settings = BTreeMap::new();
        let mut faults = Vec::new();
        for part in Part::ALL {
            let order = self.order(wish, Taken::Of(part), Of::Values);
            let given: Vec<&Given> = Given::of(part).collect();
            let rows: Vec<Vec<Option<&Value>>> = order
                .themes
                .iter()
                .flat_map(|kept| kept.settings(&self.here))
                .map(|settings| given.iter().map(|given| settings.get(given.key)).collect())
                .collect();
            let rows: Vec<&[Option<&Value>]> = rows.iter().map(Vec::as_slice).collect();
            let values = merge_layers(&rows, given.len());
            settings.extend(
                given
                    .iter()
                    .zip(values)
                    .filter_map(|(given, value)| Some((given.key, value?.clone()))),
            );
            faults.extend(order.faults);
        }
        (settings, each_once(faults))
    }

    /// Every font that a theme brings: the theme's name, and the font's.
    fn brought(&self) -> impl Iterator<Item = (&str, &str)> {
        self.themes.iter().flat_map(|kept| {
            let fonts = kept.fonts.iter();
            fonts.map(|font| (kept.name.as_str(), font.name.as_str()))
        })
    }

    /// The font called `name` that a theme brings, with that theme's name:
    /// the first of those that the fonts are taken from which has it
    /// (D1006).
    pub fn font(&self, wish: &Wish<'_>, name: &str) -> Option<(String, ThemeFont)> {
        let themes = self.order(wish, Taken::Of(Part::Fonts), Of::Files).themes;
        let mut fonts = themes
            .iter()
            .flat_map(|kept| kept.fonts.iter().map(move |font| (kept, font)));
        fonts
            .find(|(_, font)| font.name == name)
            .map(|(kept, font)| (kept.name.clone(), font.clone()))
    }

    /// The icons the themes bring, in the place of the bundled ones.
    pub fn icons(&self, wish: &Wish<'_>) -> Vec<(Icon, &ThemeIcon)> {
        let order = self.order(wish, Taken::Of(Part::Icons), Of::Files);
        let icons: Vec<Icon> = Icon::themed().map(|(_, icon)| icon).collect();
        let rows: Vec<Vec<Option<&ThemeIcon>>> = order
            .themes
            .iter()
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
                    Some(Paint::One(colour, _)) => colour,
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

    /// What is wrong with the way from the theme `id` to what gives it a
    /// part, in words for the user: its own chain, those of the themes it
    /// takes the part from, and where that ends.
    fn faults(&self, taken: Taken, id: &str, givers: &Givers<'_>) -> Vec<Fault> {
        let takes = givers.takes.iter().filter_map(|take| {
            let id = take
                .chain
                .places
                .first()
                .and_then(|at| self.themes.get(*at));
            self.fault(&id?.id, &take.chain)
        });
        let stop = givers.stop.as_ref().and_then(|stop| self.stop(taken, stop));
        let chain = self.fault(id, &givers.chain);
        chain.into_iter().chain(takes).chain(stop).collect()
    }

    /// Why a take was not followed.
    fn stop(&self, taken: Taken, stop: &TakeStop<'_>) -> Option<Fault> {
        let name = &self.themes.get(stop.by)?.name;
        let (part, id) = (taken.words(), stop.id);
        Some(Fault(match stop.fault {
            TakeFault::Missing => {
                format!("The theme {name} takes {part} from {id}, and there is no such theme")
            }
            TakeFault::Circle => {
                format!("The theme {name} takes {part} from {id}, which leads back to it")
            }
            TakeFault::TooMany => format!(
                "The theme {name} is the ninth in a row to take {part} from another, so {id} is \
                 left out"
            ),
        }))
    }

    /// The theme that the chosen `theme`, or what it extends, says `taken`
    /// comes from. Empty where that is nobody.
    pub fn said(&self, theme: &str, taken: Taken) -> String {
        let chain = theme_chain(&self.entries, theme).places;
        let says = self.says(taken);
        let said = chain.iter().find_map(|at| says.get(*at).copied().flatten());
        said.unwrap_or_default().to_owned()
    }

    /// What saving `takes`, each a part with the theme it is taken from or
    /// nothing for nobody, changes in the file of `theme`, or in that of a
    /// `new` one that extends it. A theme of the user's own loses the values
    /// that the other one sets too, since they would hide what was just
    /// taken, but not those that `draft` changes (D1210).
    pub fn taking(
        &self,
        theme: &str,
        new: bool,
        takes: &[(Taken, String)],
        draft: &Draft,
    ) -> Vec<Change> {
        let chain = theme_chain(&self.entries, theme).places;
        let own = self.named(theme).filter(|kept| kept.own && !new);
        let below = chain.get(usize::from(own.is_some())..).unwrap_or_default();
        let mut changes = Vec::new();
        for (taken, id) in takes {
            let says = self.says(*taken);
            let is_said = below
                .iter()
                .any(|at| says.get(*at).is_some_and(Option::is_some));
            // Nobody has to be said only where another theme says somebody.
            let id = Some(id.clone()).filter(|id| !id.is_empty() || is_said);
            if let (Some(own), Some(id)) = (own, id.as_deref().filter(|id| !id.is_empty())) {
                let givers = part_givers(&self.entries, &says, None, id, KYUBI);
                // Without Kyubi's own where it only stands behind all others:
                // what `theme` sets and extends comes before it there.
                let takes = givers.chosen.takes.iter().map(|take| &take.chain);
                let named: Vec<_> = takes.chain([&givers.chosen.chain]).collect();
                let mut places = givers.places;
                places.retain(|at| named.iter().any(|chain| chain.places.contains(at)));
                let givers: Vec<&Kept> = self
                    .up_to_kyubis(&places)
                    .into_iter()
                    .take_while(|kept| !std::ptr::eq(*kept, own))
                    .collect();
                changes.extend(own.hides(*taken, &givers, draft, &self.here));
            }
            changes.push(Change::From(*taken, id));
        }
        changes
    }

    fn fault(&self, id: &str, chain: &ThemeChain) -> Option<Fault> {
        let fault = chain.fault?;
        let Some(last) = chain.places.last().and_then(|at| self.themes.get(*at)) else {
            return Some(Fault(format!("There is no theme called {id}")));
        };
        let next = last.extends(&self.here).unwrap_or_default();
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
            .chain(theme.file_mistakes.iter().cloned())
            .chain(self.faint(theme))
            .collect()
    }

    /// The pairs of colours a theme gives too little contrast, scheme by
    /// scheme, for those schemes it sets (BC-1 to BC-5). Text that is
    /// unavailable needs none (WCAG 2.2 SC 1.4.3).
    fn faint(&self, theme: &Kept) -> Vec<String> {
        let set = SchemeKind::ALL.iter();
        set.filter(|kind| theme.schemes(**kind, &self.here).next().is_some())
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
    use ThemeMode::{Dark, Light};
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
            fonts: Vec::new(),
            mistakes,
            file_mistakes: Vec::new(),
        }
    }

    /// What it has of its own in those of the tables `here` that it has.
    fn overlays<'a>(
        &'a self,
        here: &'a [Platform],
    ) -> impl DoubleEndedIterator<Item = &'a theme::Overlay> {
        here.iter()
            .filter_map(|table| self.theme.platforms.get(table))
    }

    /// The id of the theme it extends.
    fn extends<'a>(&'a self, here: &'a [Platform]) -> Option<&'a str> {
        let own: Vec<Option<&str>> = self.overlays(here).map(|o| o.extends.as_deref()).collect();
        let mut rows: Vec<&[Option<&str>]> = own.iter().map(std::slice::from_ref).collect();
        let base = [self.theme.extends.as_deref()];
        rows.push(&base);
        merge_layers(&rows, 1).into_iter().next().flatten()
    }

    /// What it says of a scheme, the first before the next.
    fn schemes<'a>(
        &'a self,
        kind: SchemeKind,
        here: &'a [Platform],
    ) -> impl Iterator<Item = &'a Scheme> {
        let own = self.overlays(here).map(|own| &own.schemes);
        own.chain([&self.theme.schemes])
            .filter_map(move |schemes| schemes.get(&kind))
    }

    /// A scheme of it as rows of the merge.
    fn rows<'a>(
        &'a self,
        kind: SchemeKind,
        here: &'a [Platform],
        asked: Asked<'_>,
    ) -> Vec<Vec<Option<Paint<'a>>>> {
        let own = self
            .overlays(here)
            .map(|own| (own.schemes.get(&kind), None));
        own.chain([(self.theme.schemes.get(&kind), Some(&self.theme))])
            .map(|(scheme, theme)| row(scheme, theme, Origin::Theme, asked))
            .collect()
    }

    /// The settings it gives, those for this system first.
    fn settings<'a>(
        &'a self,
        here: &'a [Platform],
    ) -> impl Iterator<Item = &'a BTreeMap<&'static str, Value>> {
        let own = self.overlays(here).map(|own| &own.settings);
        own.chain([&self.theme.settings])
    }

    /// The values of `taken` that it sets and one of `givers` sets too, each
    /// as the change that takes it out, but for those that `draft` changes.
    /// The tables `here` of both count as the rest does.
    fn hides(
        &self,
        taken: Taken,
        givers: &[&Self],
        draft: &Draft,
        here: &[Platform],
    ) -> Vec<Change> {
        // Kyubi's own theme has a value for everything.
        let all = givers.iter().any(|kept| kept.is_kyubis());
        if let Taken::Of(part) = taken {
            let sets = |kept: &Self, key: &str| {
                let mut settings = kept.settings(here);
                settings.any(|settings| settings.contains_key(key))
            };
            let given = Given::of(part).map(|given| given.key).filter(|key| {
                let theirs = all || givers.iter().any(|kept| sets(kept, key));
                sets(self, key) && theirs && draft.setting(key).is_none()
            });
            return given.map(|key| Change::Setting(key, None)).collect();
        }
        let kinds = SchemeKind::ALL.into_iter();
        let kinds = kinds.filter(|kind| Taken::of_scheme(*kind) == taken);
        kinds
            .flat_map(|kind| {
                let own: Vec<&Scheme> = self.schemes(kind, here).collect();
                let theirs = |sets: &dyn Fn(&Scheme) -> bool| {
                    all || givers.iter().any(|kept| kept.schemes(kind, here).any(sets))
                };
                let named = |scheme: &Scheme| scheme.identity.is_some();
                let names = own.iter().any(|scheme| named(scheme)) && theirs(&named);
                let colours = Token::ALL.iter().copied().filter(|token| {
                    own.iter().any(|scheme| scheme.sets(*token))
                        && theirs(&|scheme| scheme.sets(*token))
                        && draft.colour(kind, *token).is_none()
                });
                let colours = colours.map(|token| Change::Colour(kind, token, None));
                let colours: Vec<Change> = colours.collect();
                let names = names.then_some(Change::NoIdentity(kind));
                colours.into_iter().chain(names)
            })
            .collect()
    }

    /// Whether it is Kyubi's own theme, and not one of the user's that is
    /// called so.
    fn is_kyubis(&self) -> bool {
        !self.own && self.id == KYUBI
    }

    /// The theme with the icons beside its file, those Kyubi has a use for.
    fn with_icons(mut self, read: ThemeIcons) -> Self {
        self.file_mistakes = read.mistakes;
        for (name, theirs) in read.icons {
            if let Some((_, icon)) = Icon::themed().find(|(ours, _)| *ours == name) {
                self.icons.push((icon, theirs));
            } else if Icon::keeps(&name) {
                self.file_mistakes.push(format!(
                    "icons/{name}.svg: Kyubi keeps its own, since it says whether something is safe"
                ));
            } else {
                self.file_mistakes
                    .push(format!("icons/{name}.svg: Kyubi has no icon of that name"));
            }
        }
        self
    }

    fn with_fonts(mut self, fonts: Vec<ThemeFont>) -> Self {
        self.fonts = fonts;
        self
    }

    /// The theme with one thing more that is wrong with it, where something is.
    fn with_mistake(mut self, mistake: Option<String>) -> Self {
        self.file_mistakes.extend(mistake);
        self
    }

    /// Its values.
    #[cfg(test)]
    pub(super) const fn theme(&self) -> &Theme {
        &self.theme
    }

    /// Whether nothing is wrong with its files.
    pub const fn is_sound(&self) -> bool {
        self.mistakes.is_empty() && self.file_mistakes.is_empty()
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
    /// Gives a token another colour.
    pub(super) fn set(&mut self, token: Token, colour: Rgb) {
        let at = Token::ALL.iter().position(|t| *t == token);
        if let Some(place) = at.and_then(|at| self.tokens.get_mut(at)) {
            *place = colour.into();
        }
    }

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

/// What a read of the user's themes found beside those the library had.
pub(crate) struct Looked {
    /// Whether they say something else now.
    pub changed: bool,
    /// The themes whose files are gone or empty, and which stay as they were
    /// until the next read.
    pub held: Vec<String>,
}

/// Reads the user's own themes under `config` again. One whose file is gone
/// or empty stays as it was, unless it is one of `gone`: those were already
/// when they were read before.
pub(crate) fn look(config: &Path, gone: &[String]) -> Looked {
    let before = of_config(config);
    let mut read = Library::read(config, Some(&before));
    let nothing = Theme::default();
    let is_gone = |theme: &&Kept| {
        let now = read.own().find(|now| now.id == theme.id);
        now.is_none_or(|now| now.theme == nothing && theme.theme != nothing)
    };
    let (kept, held): (Vec<Kept>, Vec<String>) = before
        .own()
        .filter(is_gone)
        .filter(|theme| !gone.contains(&theme.id))
        .map(|theme| (theme.clone(), theme.id.clone()))
        .unzip();
    if !held.is_empty() {
        let others = read.own().filter(|t| !held.contains(&t.id)).cloned();
        let mut own: Vec<Kept> = kept.into_iter().chain(others).collect();
        own.sort_by(|a, b| a.id.cmp(&b.id));
        read = Library::of(own);
    }
    let changed = !before.own().eq(read.own());
    if changed {
        LOADED.set(Some((config.to_path_buf(), Rc::new(read))));
    }
    Looked { changed, held }
}

/// The themes as the choices of the settings `appearance.colours.theme` and
/// `appearance.from.*`, the latter with the chosen theme first, and the
/// fonts as those of `appearance.fonts.*`.
pub(crate) fn choices(key: &str) -> Option<Vec<Choice>> {
    let chosen = match key {
        "appearance.colours.theme" => None,
        "appearance.from.light_colours" | "appearance.from.dark_colours" => Some(Choice {
            value: String::new(),
            label: "The chosen theme".to_owned(),
            description: "Use the theme's own colours.".to_owned(),
        }),
        key if key.starts_with("appearance.from.") => Some(Choice {
            value: String::new(),
            label: "The chosen theme".to_owned(),
            description: "Use the theme's own.".to_owned(),
        }),
        _ => return super::fonts::choices(key, library().brought()),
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
