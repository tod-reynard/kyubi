// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Theme files: `<config>/themes/<id>/theme.{toml,jsonc,yaml}`
//! ([ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#theme-files-and-tokens),
//! D880, D882). This module turns a file into a [`Theme`] and says what is
//! wrong with it, line by line. Which theme gives which value is the core's
//! answer (`kyubi_core::theme_lookup`, D881).
//!
//! A theme may come from a stranger, so a file is read up to
//! [`MAX_FILE_BYTES`], holds values and nothing that runs, and each value has
//! bounds. Reading is fault tolerant by value: a bad one is left out and
//! reported, and comes from the next theme then.

mod colour;
mod font;
mod icon;
mod parts;
mod picture;
mod platform;
mod recipe;
mod save;
mod schema;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_json::Value;

pub use colour::{Colour, ColourError};
pub use font::{FONTS_DIR, FontFiles, ThemeFont, read_font};
pub(crate) use icon::ICONS_DIR;
pub use icon::{ThemeIcon, ThemeIcons, read_icon};
use parts::FROM;
pub use parts::{Given, Part, Taken};
pub use picture::{IMAGES_DIR, MAX_PICTURE_BYTES, NO_PICTURE, PICTURE, read_picture};
pub use platform::{Overlay, Platform};
pub use recipe::{Recipe, RecipeError, Role};
pub use save::{
    Change, NewTheme, SaveError, changed, free_theme_id, names_in_themes, save_theme, set_aside,
};
pub(crate) use schema::THEME_ID;
pub use schema::theme_schema;

use crate::here::theme_stays;
use crate::read::{Diagnostic, Severity};
use crate::schema::FileFormat;
use crate::store::{parse, valid_profile_name};
use crate::tree::{Entry, Node, NodeValue, line_col};

/// The directory of the user's own themes under `<config>`.
pub const THEMES_DIR: &str = "themes";
/// The most bytes of a theme file that are read.
pub const MAX_FILE_BYTES: u64 = 256 * 1024;
/// The most themes of the user's own that are read.
pub const MAX_THEMES: usize = 256;
/// The most identity colours a scheme gives (D116).
pub const MAX_IDENTITY: usize = 24;
/// The most characters of a theme's name, and of its author's and licence's.
const MAX_NAME: usize = 64;
/// The most characters of a theme's description.
const MAX_DESCRIPTION: usize = 200;

/// One of a theme's four colour schemes (D880).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SchemeKind {
    /// `light`.
    Light,
    /// `dark`.
    Dark,
    /// `light_high_contrast`.
    LightHighContrast,
    /// `dark_high_contrast`.
    DarkHighContrast,
}

impl SchemeKind {
    /// The four, in the order a file has them.
    pub const ALL: [Self; 4] = [
        Self::Light,
        Self::Dark,
        Self::LightHighContrast,
        Self::DarkHighContrast,
    ];

    /// Its table in a theme file.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::LightHighContrast => "light_high_contrast",
            Self::DarkHighContrast => "dark_high_contrast",
        }
    }
}

macro_rules! tokens {
    ($($variant:ident $name:literal $about:literal,)*) => {
        /// A named colour of a scheme.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Token {
            $(#[doc = $about] $variant,)*
        }

        impl Token {
            /// Every token, in the order a file has them.
            pub const ALL: &[Self] = &[$(Self::$variant,)*];

            /// Its key in a scheme's table.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self { $(Self::$variant => $name,)* }
            }

            /// What is drawn in it.
            #[must_use]
            pub const fn about(self) -> &'static str {
                match self { $(Self::$variant => $about,)* }
            }
        }
    };
}

tokens! {
    Background "background" "Behind everything: the window bar, the space rail, tab bars and the status bar.",
    Surface "surface" "What is read: timelines, lists and the room tree.",
    SurfaceRaised "surface_raised" "What is lifted off it: the composer, chips and buttons.",
    Overlay "overlay" "What floats: the command palette, menus and dialogs.",
    Border "border" "The outline of a control. It needs 3:1 against every surface.",
    Divider "divider" "The hairline between regions.",
    Text "text" "Text. It needs 4.5:1 against every surface.",
    TextMuted "text_muted" "Secondary text: times, counts and placeholders.",
    TextDisabled "text_disabled" "The text of what is unavailable.",
    Link "link" "Links, references and the selection's edge.",
    CodeBackground "code_background" "Behind code and quoted text.",
    Accent "accent" "The focused panel's frame and the primary button.",
    OnAccent "on_accent" "Text on `accent` and on `highlight_badge`.",
    FocusRing "focus_ring" "The ring around what has the keyboard.",
    Selection "selection" "The selected entry or row.",
    Hover "hover" "What the pointer is over.",
    Danger "danger" "Errors and refusals. Warnings about encryption keep Kyubi's own colour.",
    Warning "warning" "What needs care. Warnings about encryption keep Kyubi's own colour.",
    Success "success" "What went well. The lock of an encrypted room keeps Kyubi's own colour.",
    MentionHighlight "mention_highlight" "Behind a message that mentions you.",
    UnreadBadge "unread_badge" "A quiet count, such as of running tasks, and a word beside a room.",
    HighlightBadge "highlight_badge" "A count of mentions.",
    OwnMessage "own_message" "Behind your own messages.",
    Spoiler "spoiler" "A hidden spoiler.",
    HintLabelBackground "hint_label_background" "Behind the letters of a hint label.",
    HintLabelText "hint_label_text" "The letters of a hint label.",
}

impl Token {
    /// The token of a key in a scheme's table.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|t| t.name() == name)
    }
}

/// The key of a scheme's identity colours.
const IDENTITY: &str = "identity";

/// The colours one scheme sets, which need not be all of them. It is also
/// the value of `appearance.custom.<scheme>`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scheme {
    /// The tokens it sets to a colour.
    pub colours: BTreeMap<Token, Colour>,
    /// Those whose colour depends on the system's (D1221), none of which is
    /// among `colours`.
    pub recipes: BTreeMap<Token, Recipe>,
    /// The anchors of the identity palette (D116), one to [`MAX_IDENTITY`].
    pub identity: Option<Vec<Colour>>,
}

impl Scheme {
    /// Whether it says what colour a token has.
    #[must_use]
    pub fn sets(&self, token: Token) -> bool {
        self.colours.contains_key(&token) || self.recipes.contains_key(&token)
    }

    /// Whether it says nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.colours.is_empty() && self.recipes.is_empty() && self.identity.is_none()
    }

    /// Leaves a token out.
    fn take_out(&mut self, token: Token) {
        self.colours.remove(&token);
        self.recipes.remove(&token);
    }

    /// Has a token made so.
    fn put(&mut self, token: Token, recipe: Recipe) {
        match recipe {
            Recipe::Colour(colour) => {
                self.recipes.remove(&token);
                self.colours.insert(token, colour);
            }
            recipe => {
                self.colours.remove(&token);
                self.recipes.insert(token, recipe);
            }
        }
    }
}

impl Serialize for Scheme {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let colours = self
            .colours
            .iter()
            .map(|(token, colour)| (token.name(), Value::String(colour.to_string())));
        let recipes = self
            .recipes
            .iter()
            .map(|(token, recipe)| (token.name(), Value::String(recipe.to_string())));
        let identity = self.identity.iter().map(|list| {
            let list = list.iter().map(|c| Value::String(c.to_string())).collect();
            (IDENTITY, Value::Array(list))
        });
        serializer.collect_map(colours.chain(recipes).chain(identity))
    }
}

impl<'de> Deserialize<'de> for Scheme {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut scheme = Self::default();
        for (key, value) in BTreeMap::<String, Value>::deserialize(deserializer)? {
            let text = |value: &'_ Value| {
                let text = value.as_str().map(str::to_owned);
                text.ok_or_else(|| de::Error::custom(format!("{key} wants {WANTED}")))
            };
            let one = |value: &Value| -> Result<Colour, D::Error> {
                text(value)?
                    .parse()
                    .map_err(|e| de::Error::custom(format!("{key}: {e}")))
            };
            if key == IDENTITY {
                let list = value
                    .as_array()
                    .filter(|l| (1..=MAX_IDENTITY).contains(&l.len()))
                    .ok_or_else(|| de::Error::custom(IDENTITY_WANTED))?;
                scheme.identity = Some(list.iter().map(one).collect::<Result<_, _>>()?);
            } else if let Some(token) = Token::from_name(&key) {
                let recipe = text(&value)?.parse();
                scheme.put(
                    token,
                    recipe.map_err(|e| de::Error::custom(format!("{key}: {e}")))?,
                );
            } else {
                return Err(de::Error::custom(format!("no colour is called {key}")));
            }
        }
        Ok(scheme)
    }
}

/// What a colour looks like, for a message.
const WANTED: &str = "a colour in quotes, such as \"#5bc7c5\" or \"oklch(0.76 0.1 195)\"";
/// What the identity colours look like, for a message.
const IDENTITY_WANTED: &str = "identity wants a list of 1 to 24 colours";

/// How far a theme lets the identity palette grow from its anchors (D117).
/// The bands and the gap are in millionths of Oklab.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Growth {
    /// Whether it may grow at all.
    pub grow: Option<bool>,
    /// The most an added colour's lightness is from the anchors'.
    pub lightness_band: Option<u32>,
    /// The most its chroma is from theirs.
    pub chroma_band: Option<u32>,
    /// The least distance between two colours.
    pub gap: Option<u32>,
}

/// A theme as its file gives it. Everything it leaves out is `None` or
/// missing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Theme {
    /// What it is called; empty when the file does not say.
    pub name: String,
    /// One sentence about it.
    pub description: String,
    /// Who made it.
    pub author: String,
    /// Its licence.
    pub licence: String,
    /// The id of the theme it extends.
    pub extends: Option<String>,
    /// Its schemes, each with what it sets.
    pub schemes: BTreeMap<SchemeKind, Scheme>,
    /// How its identity palette grows.
    pub growth: Growth,
    /// The settings it gives, by their keys (D886).
    pub settings: BTreeMap<&'static str, Value>,
    /// The ids of the themes it takes parts from, each empty where it takes
    /// the part from nobody, whatever a theme it extends says (D1210).
    pub from: BTreeMap<Taken, String>,
    /// What it has of its own for some systems, which goes before the rest
    /// there (D1221).
    pub platforms: BTreeMap<Platform, Overlay>,
}

/// What reading a theme file gave.
#[derive(Debug, Clone)]
pub struct ReadTheme {
    /// The theme, or `None` when the text could not be read at all.
    pub theme: Option<Theme>,
    /// What is wrong with it, in file order.
    pub diagnostics: Vec<Diagnostic>,
}

impl ReadTheme {
    /// Whether a value or the whole file could not be used.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error)
    }
}

/// Whether `id` can name a theme's directory: 1 to 32 of `a-z`, `0-9`, `-`
/// and `_`, the first a letter or a digit.
#[must_use]
pub fn valid_theme_id(id: &str) -> bool {
    valid_profile_name(id)
}

/// Reads a theme file's text.
#[must_use]
pub fn read_theme(text: &str, format: FileFormat) -> ReadTheme {
    let mut reader = Reader {
        text,
        palette: BTreeMap::new(),
        diagnostics: Vec::new(),
    };
    let theme = match parse(text, format) {
        Ok((root, further)) => {
            if let Some(more) = further {
                reader.error(more.range, "syntax", &more.message);
            }
            reader.theme(&root)
        }
        Err(e) => {
            reader.error(e.range, "syntax", &e.message);
            None
        }
    };
    ReadTheme {
        theme,
        diagnostics: reader.diagnostics,
    }
}

struct Reader<'a> {
    text: &'a str,
    palette: BTreeMap<String, Recipe>,
    diagnostics: Vec<Diagnostic>,
}

impl Reader<'_> {
    fn report(
        &mut self,
        range: std::ops::Range<usize>,
        severity: Severity,
        code: &'static str,
        message: &str,
    ) {
        self.diagnostics.push(Diagnostic {
            start: line_col(self.text, range.start),
            range,
            severity,
            code,
            key: None,
            message: message.to_owned(),
        });
    }

    fn error(&mut self, range: std::ops::Range<usize>, code: &'static str, message: &str) {
        self.report(range, Severity::Error, code, message);
    }

    fn unknown(&mut self, entry: &Entry, place: &str) {
        let message = format!("{place} has no value called {}", quoted(&entry.key));
        self.report(
            entry.key_span.clone(),
            Severity::Warning,
            "unknown",
            &message,
        );
    }

    /// The entries of a table, each key once: the last one counts, and the
    /// ones before it are reported.
    fn table<'n>(&mut self, node: &'n Node, what: &str) -> Vec<&'n Entry> {
        let Some(entries) = node.entries() else {
            self.error(node.span.clone(), "type", &format!("{what} wants a table"));
            return Vec::new();
        };
        let mut kept = Vec::with_capacity(entries.len());
        for (at, entry) in entries.iter().enumerate() {
            let later = entries.iter().skip(at + 1).any(|e| e.key == entry.key);
            if later {
                let message = format!("{} is set again further down", quoted(&entry.key));
                self.report(
                    entry.key_span.clone(),
                    Severity::Warning,
                    "duplicate",
                    &message,
                );
            } else {
                kept.push(entry);
            }
        }
        kept
    }

    fn theme(&mut self, root: &Node) -> Option<Theme> {
        root.entries().or_else(|| {
            self.error(root.span.clone(), "type", "a theme wants a table");
            None
        })?;
        let mut theme = Theme::default();
        let entries = self.table(root, "a theme");
        // Names of colours count wherever the palette stands in the file.
        for entry in entries.iter().filter(|e| e.key == "palette") {
            self.read_palette(&entry.value);
        }
        for entry in entries {
            let value = &entry.value;
            let scheme = SchemeKind::ALL.into_iter().find(|s| s.name() == entry.key);
            if let Some(kind) = scheme {
                let read = self.scheme(value, kind.name());
                theme.schemes.insert(kind, read);
                continue;
            }
            if let Some(part) = Part::ALL.into_iter().find(|p| p.name() == entry.key) {
                self.part(value, part, &mut theme.settings);
                continue;
            }
            match entry.key.as_str() {
                "$schema" | "palette" => {}
                platform::TABLE => theme.platforms = self.platforms(value),
                "name" => theme.name = self.words(entry, MAX_NAME),
                "description" => theme.description = self.words(entry, MAX_DESCRIPTION),
                "author" => theme.author = self.words(entry, MAX_NAME),
                "licence" => theme.licence = self.words(entry, MAX_NAME),
                "extends" => theme.extends = self.extends(value),
                IDENTITY => theme.growth = self.growth(value),
                FROM => theme.from = self.from(value),
                _ => self.unknown(entry, "a theme"),
            }
        }
        if theme.name.is_empty() && !self.diagnostics.iter().any(|d| d.code == "name") {
            self.report(0..0, Severity::Warning, "name", "the theme has no name");
        }
        Some(theme)
    }

    /// A line of text that Kyubi shows. Characters that would hide or turn
    /// round what stands beside them are refused (D882).
    fn words(&mut self, entry: &Entry, most: usize) -> String {
        let NodeValue::String(text) = &entry.value.value else {
            let message = format!("{} wants text in quotes", entry.key);
            self.error(entry.value.span.clone(), "type", &message);
            return String::new();
        };
        if text.chars().count() > most || text.chars().any(hides) {
            let message = format!(
                "{} wants one line of at most {most} visible characters",
                entry.key
            );
            self.error(entry.value.span.clone(), "name", &message);
            return String::new();
        }
        text.trim().to_owned()
    }

    fn extends(&mut self, node: &Node) -> Option<String> {
        if let NodeValue::String(id) = &node.value
            && valid_theme_id(id)
        {
            return Some(id.clone());
        }
        self.error(
            node.span.clone(),
            "type",
            "extends wants the name of another theme's folder",
        );
        None
    }

    /// The `[from]` table (D1210).
    fn from(&mut self, node: &Node) -> BTreeMap<Taken, String> {
        let mut from = BTreeMap::new();
        for entry in self.table(node, FROM) {
            let Some(taken) = Taken::ALL.into_iter().find(|t| t.name() == entry.key) else {
                self.unknown(entry, FROM);
                continue;
            };
            match &entry.value.value {
                NodeValue::String(id) if id.is_empty() || valid_theme_id(id) => {
                    from.insert(taken, id.clone());
                }
                _ => {
                    let message = format!(
                        "{} wants the name of another theme's folder, or \"\" for none",
                        entry.key
                    );
                    self.error(entry.value.span.clone(), "type", &message);
                }
            }
        }
        from
    }

    fn read_palette(&mut self, node: &Node) {
        for entry in self.table(node, "palette") {
            let read = match &entry.value.value {
                NodeValue::String(text) => text.parse::<Recipe>().map_err(|e| e.to_string()),
                _ => Err(format!("it wants {WANTED}")),
            };
            match read {
                Ok(recipe) => {
                    self.palette.insert(entry.key.clone(), recipe);
                }
                Err(why) => {
                    let message = format!("{}: {why}", quoted(&entry.key));
                    self.error(entry.value.span.clone(), "colour", &message);
                }
            }
        }
    }

    /// A colour: written out, the name of one of the palette's, or how it is
    /// made from others.
    fn recipe(&mut self, node: &Node, key: &str) -> Option<Recipe> {
        let why = match &node.value {
            NodeValue::String(text) => {
                match Recipe::read(text, &|name| self.palette.get(name).cloned()) {
                    Ok(recipe) => return Some(recipe),
                    Err(e) => e.to_string(),
                }
            }
            _ => format!("it wants {WANTED}"),
        };
        self.error(node.span.clone(), "colour", &format!("{key}: {why}"));
        None
    }

    /// A colour that is the same on every system.
    fn colour(&mut self, node: &Node, key: &str) -> Option<Colour> {
        if let Recipe::Colour(colour) = self.recipe(node, key)? {
            return Some(colour);
        }
        let message = format!("{key} can't be a colour of the system's");
        self.error(node.span.clone(), "colour", &message);
        None
    }

    fn scheme(&mut self, node: &Node, name: &str) -> Scheme {
        let mut scheme = Scheme::default();
        for entry in self.table(node, name) {
            if entry.key == IDENTITY {
                scheme.identity = self.identity(&entry.value);
            } else if let Some(token) = Token::from_name(&entry.key) {
                if let Some(recipe) = self.recipe(&entry.value, token.name()) {
                    scheme.put(token, recipe);
                }
            } else {
                self.unknown(entry, name);
            }
        }
        scheme
    }

    /// The identity colours, all or none: a list with a hole would give
    /// people other colours than the theme's author saw.
    fn identity(&mut self, node: &Node) -> Option<Vec<Colour>> {
        let NodeValue::Array(items) = &node.value else {
            self.error(node.span.clone(), "type", IDENTITY_WANTED);
            return None;
        };
        if !(1..=MAX_IDENTITY).contains(&items.len()) {
            self.error(node.span.clone(), "type", IDENTITY_WANTED);
            return None;
        }
        let read: Vec<Option<Colour>> = items.iter().map(|n| self.colour(n, IDENTITY)).collect();
        read.into_iter().collect()
    }

    /// The settings of a `[shape]`, `[fonts]` or `[icons]` table, each checked as the
    /// setting it is.
    fn part(&mut self, node: &Node, part: Part, settings: &mut BTreeMap<&'static str, Value>) {
        for entry in self.table(node, part.name()) {
            let given = Given::named(part, &entry.key);
            let Some((given, meta)) = given.and_then(|g| Some((g, g.setting()?))) else {
                self.unknown(entry, part.name());
                continue;
            };
            let value = entry.value.to_json();
            if let Err(e) = (meta.check)(value.clone()) {
                let message = format!("{}: {}", entry.key, e.message);
                self.error(entry.value.span.clone(), "type", &message);
            } else {
                settings.insert(given.key, value);
            }
        }
    }

    fn growth(&mut self, node: &Node) -> Growth {
        let mut growth = Growth::default();
        for entry in self.table(node, IDENTITY) {
            match entry.key.as_str() {
                "grow" => match entry.value.value {
                    NodeValue::Bool(on) => growth.grow = Some(on),
                    _ => self.error(entry.value.span.clone(), "type", "grow wants true or false"),
                },
                "lightness_band" => growth.lightness_band = self.share(entry),
                "chroma_band" => growth.chroma_band = self.share(entry),
                "gap" => growth.gap = self.share(entry),
                _ => self.unknown(entry, IDENTITY),
            }
        }
        growth
    }

    /// A number from 0 to 1, in millionths.
    fn share(&mut self, entry: &Entry) -> Option<u32> {
        let number = match &entry.value.value {
            NodeValue::Number(n) => n.as_f64().filter(|n| (0.0..=1.0).contains(n)),
            _ => None,
        };
        if number.is_none() {
            let message = format!("{} wants a number from 0 to 1", entry.key);
            self.error(entry.value.span.clone(), "range", &message);
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the number is from 0 to 1, so the product is from 0 to a million"
        )]
        number.map(|n| (n * 1e6).round() as u32)
    }
}

/// Whether a character would hide itself or change how its neighbours are
/// read: controls, the marks that turn the writing direction, and those
/// without a width.
pub(crate) fn hides(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{feff}'
        )
}

/// Whether `name` can name a file or folder of a theme (D882, D1006): one
/// name of ASCII letters, digits, `.`, `-` and `_`, which leads nowhere else.
fn is_plain_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// A key or value of the file for a message, cut to 40 characters.
fn quoted(text: &str) -> String {
    let shown: String = text.chars().filter(|c| !hides(*c)).take(40).collect();
    let cut = if text.chars().count() > 40 { "…" } else { "" };
    format!("\"{shown}{cut}\"")
}

/// One of the user's own themes.
#[derive(Debug, Clone)]
pub struct OwnTheme {
    /// The name of its directory.
    pub id: String,
    /// Its file.
    pub path: PathBuf,
    /// What reading it gave.
    pub read: ReadTheme,
    /// The icons beside it.
    pub icons: ThemeIcons,
    /// The fonts it brings.
    pub fonts: Vec<ThemeFont>,
    /// What is wrong with the picture it names, where something is. The
    /// theme that was read then names none, and otherwise the picture's whole
    /// path.
    pub picture_mistake: Option<String>,
}

/// The file of the theme in `dir`: the first of `theme.toml`, `theme.jsonc`
/// and `theme.yaml` that is there.
#[must_use]
pub fn theme_file(dir: &Path) -> Option<(PathBuf, FileFormat)> {
    [
        ("theme.toml", FileFormat::Toml),
        ("theme.jsonc", FileFormat::Jsonc),
        ("theme.yaml", FileFormat::Yaml),
        ("theme.yml", FileFormat::Yaml),
    ]
    .into_iter()
    .map(|(name, format)| (dir.join(name), format))
    .find(|(path, _)| path.is_file())
}

/// The ids that the directories in `themes/` under `config` have as names, in
/// order. A theme with a link to another computer is passed over (D1007).
fn theme_ids(config: &Path) -> std::io::Result<Vec<String>> {
    let themes = config.join(THEMES_DIR);
    let entries = match std::fs::read_dir(&themes) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut ids = Vec::new();
    for entry in entries {
        if let Ok(id) = entry?.file_name().into_string()
            && valid_theme_id(&id)
        {
            ids.push(id);
        }
    }
    ids.sort_unstable();
    ids.truncate(MAX_THEMES);
    ids.retain(|id| theme_stays(&themes.join(id), config));
    Ok(ids)
}

/// The user's own themes under `<config>/themes/`, by id. A directory
/// without a theme file, whose name cannot be an id, or with a link to
/// another computer is passed over. None
/// when there is no such directory.
///
/// # Errors
///
/// The directory is there and cannot be listed.
pub fn own_themes(config: &Path) -> std::io::Result<Vec<OwnTheme>> {
    let ids = theme_ids(config)?;
    Ok(ids
        .into_iter()
        .filter_map(|id| {
            let dir = config.join(THEMES_DIR).join(&id);
            let (path, format) = theme_file(&dir)?;
            let mut read = read_file(&path, format);
            let picture_mistake = read
                .theme
                .as_mut()
                .and_then(|theme| picture::place(theme, &dir).err());
            let icons = icon::read_icons(&dir);
            let fonts = font::fonts(&dir);
            Some(OwnTheme {
                id,
                path,
                read,
                icons,
                fonts,
                picture_mistake,
            })
        })
        .collect())
}

/// The directories under `config` in which a change can change what
/// [`own_themes`] finds, or what the files it names hold: `themes/`, each
/// theme's, and those of its icons, its pictures and each of its fonts. Only
/// those that are there.
#[must_use]
pub fn theme_dirs(config: &Path) -> Vec<PathBuf> {
    let themes = config.join(THEMES_DIR);
    let own = theme_ids(config).unwrap_or_default().into_iter();
    let own = own.map(|id| themes.join(id));
    let mut dirs: Vec<PathBuf> = own
        .flat_map(|dir| {
            let fonts = font::fonts(&dir).into_iter().map(|font| font.folder);
            let assets = [ICONS_DIR, IMAGES_DIR, FONTS_DIR].map(|name| dir.join(name));
            fonts.chain(assets).chain([dir])
        })
        .chain([themes.clone()])
        .filter(|dir| dir.is_dir())
        .collect();
    dirs.sort_unstable();
    dirs
}

/// Reads one theme file. One that cannot be read, is too large or is not
/// UTF-8 gives no theme and says why.
fn read_file(path: &Path, format: FileFormat) -> ReadTheme {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    let read = std::fs::File::open(path)
        .and_then(|file| file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes));
    let why = match read {
        Err(_) => "the file cannot be read",
        Ok(n) if u64::try_from(n).is_ok_and(|n| n > MAX_FILE_BYTES) => {
            "the file is larger than 256 KiB"
        }
        Ok(_) => match String::from_utf8(bytes) {
            Ok(text) => return read_theme(&text, format),
            Err(_) => "the file is not UTF-8",
        },
    };
    ReadTheme {
        theme: None,
        diagnostics: vec![Diagnostic {
            range: 0..0,
            start: line_col("", 0),
            severity: Severity::Error,
            code: "file",
            key: None,
            message: why.to_owned(),
        }],
    }
}
