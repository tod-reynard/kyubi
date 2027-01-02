// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The first registered settings: the keys milestone M3 needs, with the
//! defaults, scopes and merge kinds of
//! [configuration.md, Initial registry outline](../../../docs/configuration.md#initial-registry-outline).
//!
//! Doc comments on fields are end-user text: they become each setting's
//! description in the settings UI and in editors' hovers.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use kyubi_core::appearance::{ZOOM_DEFAULT, ZOOM_MAX, ZOOM_MIN};
use kyubi_core::decoding::MOST_IN_HAND;
use kyubi_core::media_limits as limits;
use kyubi_core::wheel::{SPEED_DEFAULT, SPEED_MAX, SPEED_MIN};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

use crate::shape::AUTO;
use crate::theme::{Part, Scheme, Taken};
use crate::{SafeOrder, Setting};

/// What Kyubi writes to its log. Logs never hold message content or Matrix
/// identifiers, whatever the filter says.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "advanced.logs")]
pub struct Log {
    /// # Log filter
    /// Which log records are kept, in `EnvFilter` directive syntax: `info`
    /// for Kyubi itself and `warn` for everything else by default.
    ///
    /// `kyubi --log-filter` overrides this for one run, and the log view
    /// can set it until Kyubi exits. No filter turns off the redaction of
    /// the records it keeps.
    #[setting(max_scope = "application", session, keywords = ["log", "debug", "trace"])]
    pub filter: String,

    /// # Write log files
    /// Keep Kyubi's log in encrypted files too, the newest ten of up to
    /// 8 MB each. They hold what the log view shows with names and
    /// addresses replaced. `kyubi logs` reads them. Off, the log is only in
    /// memory and gone when Kyubi quits.
    #[setting(max_scope = "application", safe = false, tags = ["privacy"], keywords = ["log", "debug", "file", "disk"])]
    pub to_file: bool,

    /// # Keep reports of freezes and crashes
    /// When the window stops answering for 5 seconds, or a part of Kyubi
    /// fails, keep an encrypted report on this computer: how long it was,
    /// which functions it was in, and the names of the last log events. It
    /// holds no messages, names, rooms or addresses, and is never sent. The
    /// newest ten are kept. The log view shows them.
    #[setting(max_scope = "application", safe = false, tags = ["privacy"], keywords = ["log", "debug", "freeze", "hang", "crash", "disk"])]
    pub reports: bool,
}

impl Default for Log {
    fn default() -> Self {
        Self {
            filter: "warn,kyubi=info".to_owned(),
            to_file: false,
            reports: true,
        }
    }
}

/// Light or dark appearance.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AppearanceMode {
    /// Follow the operating system's light or dark setting.
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

/// How strongly the theme's colours stand apart (D400, D401).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Contrast {
    /// Follow the operating system's high-contrast setting.
    #[default]
    System,
    /// The ordinary light and dark themes.
    Normal,
    /// The high-contrast light and dark themes.
    High,
}

/// How the focused panel is marked: by a border of this colour while the
/// centre is split, by dimming the others, or not at all.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum FocusMark {
    /// A border in the colour of the room the panel shows, or in the theme's
    /// accent where it shows none.
    #[default]
    Room,
    /// A border in the theme's accent.
    Accent,
    /// A grey border.
    Neutral,
    /// No border. Every other panel is dimmed, and all of them while the
    /// navigator or another dock has the focus.
    Dim,
    /// No border. The bar over every other panel is paler, and nothing else
    /// of them is (D1223).
    TabOnly,
    /// No border, and nothing is dimmed.
    Off,
}

/// When the names in a change of a room have their identity colours (D1407).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ChangeNames {
    /// While the pointer is on the line, or the selection rests on it.
    #[default]
    AtHand,
    /// At all times.
    Always,
    /// At no time: the names are muted as the words around them are.
    Never,
}

/// The face emoji are drawn in (D133, D212): the system's, which is the
/// default, and then the bundled sets by name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum EmojiStyle {
    /// The system's emoji face, with Twemoji's flags where it has none.
    #[default]
    System,
    /// Blobmoji, Google's older blob-shaped emoji kept up to date, bundled
    /// with Kyubi.
    Blobmoji,
    /// Noto, Google's emoji, bundled with Kyubi without their shading.
    Noto,
    /// OpenMoji, bundled with Kyubi.
    #[serde(rename = "openmoji")]
    OpenMoji,
    /// Twemoji, bundled with Kyubi.
    Twemoji,
}

/// The size everything in a window is drawn at, in percent: from 50 to 300,
/// the bounds of the core's zoom levels (D170, ZM-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct Zoom(u32);

impl Zoom {
    /// The zoom in percent.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl Default for Zoom {
    fn default() -> Self {
        Self(ZOOM_DEFAULT)
    }
}

impl TryFrom<u32> for Zoom {
    type Error = OutOfBounds;

    fn try_from(value: u32) -> Result<Self, OutOfBounds> {
        if (ZOOM_MIN..=ZOOM_MAX).contains(&value) {
            Ok(Self(value))
        } else {
            Err(OutOfBounds {
                min: ZOOM_MIN,
                max: ZOOM_MAX,
            })
        }
    }
}

impl From<Zoom> for u32 {
    fn from(value: Zoom) -> Self {
        value.0
    }
}

impl JsonSchema for Zoom {
    fn schema_name() -> Cow<'static, str> {
        "Zoom".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "integer", "minimum": ZOOM_MIN, "maximum": ZOOM_MAX })
    }
}

/// How thick the lines of the icons are, in percent of the thickness their
/// set draws them with: from 50 to 200 (D600).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct IconStroke(u32);

impl IconStroke {
    /// Half the set's own thickness: one unit of Lucide's grid of 24.
    const MIN: u32 = 50;
    /// Twice the set's own thickness, where small icons begin to fill in.
    const MAX: u32 = 200;

    /// The thickness in percent.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl Default for IconStroke {
    /// D601: as the icon set draws them.
    fn default() -> Self {
        Self(100)
    }
}

impl TryFrom<u32> for IconStroke {
    type Error = OutOfBounds;

    fn try_from(value: u32) -> Result<Self, OutOfBounds> {
        if (Self::MIN..=Self::MAX).contains(&value) {
            Ok(Self(value))
        } else {
            Err(OutOfBounds {
                min: Self::MIN,
                max: Self::MAX,
            })
        }
    }
}

impl From<IconStroke> for u32 {
    fn from(value: IconStroke) -> Self {
        value.0
    }
}

impl JsonSchema for IconStroke {
    fn schema_name() -> Cow<'static, str> {
        "IconStroke".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "integer", "minimum": Self::MIN, "maximum": Self::MAX })
    }
}

/// A whole number from `MIN` to `MAX`, which is `USUAL` where nobody sets it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct Within<const MIN: u32, const MAX: u32, const USUAL: u32>(u32);

impl<const MIN: u32, const MAX: u32, const USUAL: u32> Within<MIN, MAX, USUAL> {
    /// The number.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl<const MIN: u32, const MAX: u32, const USUAL: u32> Default for Within<MIN, MAX, USUAL> {
    fn default() -> Self {
        Self(USUAL)
    }
}

impl<const MIN: u32, const MAX: u32, const USUAL: u32> TryFrom<u32> for Within<MIN, MAX, USUAL> {
    type Error = OutOfBounds;

    fn try_from(value: u32) -> Result<Self, OutOfBounds> {
        if (MIN..=MAX).contains(&value) {
            Ok(Self(value))
        } else {
            Err(OutOfBounds { min: MIN, max: MAX })
        }
    }
}

impl<const MIN: u32, const MAX: u32, const USUAL: u32> From<Within<MIN, MAX, USUAL>> for u32 {
    fn from(value: Within<MIN, MAX, USUAL>) -> Self {
        value.0
    }
}

impl<const MIN: u32, const MAX: u32, const USUAL: u32> JsonSchema for Within<MIN, MAX, USUAL> {
    fn schema_name() -> Cow<'static, str> {
        format!("Within{MIN}To{MAX}").into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "integer", "minimum": MIN, "maximum": MAX })
    }
}

/// A whole number from `MIN` to `MAX`, or `auto`, which leaves it to Kyubi.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OrAuto<const MIN: u32, const MAX: u32> {
    /// `auto`.
    #[default]
    Auto,
    /// The number.
    Set(Within<MIN, MAX, MIN>),
}

impl<const MIN: u32, const MAX: u32> OrAuto<MIN, MAX> {
    /// The number, or `None` for `auto`.
    #[must_use]
    pub const fn get(self) -> Option<u32> {
        match self {
            Self::Auto => None,
            Self::Set(number) => Some(number.get()),
        }
    }
}

impl<const MIN: u32, const MAX: u32> TryFrom<u32> for OrAuto<MIN, MAX> {
    type Error = OutOfBounds;

    fn try_from(value: u32) -> Result<Self, OutOfBounds> {
        value.try_into().map(Self::Set)
    }
}

impl<const MIN: u32, const MAX: u32> Serialize for OrAuto<MIN, MAX> {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match self.get() {
            None => to.serialize_str(AUTO),
            Some(number) => to.serialize_u32(number),
        }
    }
}

impl<'de, const MIN: u32, const MAX: u32> Deserialize<'de> for OrAuto<MIN, MAX> {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        use serde::de::Error as _;

        let refuse = || {
            D::Error::custom(format_args!(
                "expected auto, or a number from {MIN} to {MAX}"
            ))
        };
        match serde_json::Value::deserialize(from)? {
            serde_json::Value::String(word) if word == AUTO => Ok(Self::Auto),
            serde_json::Value::Number(number) => number
                .as_u64()
                .and_then(|n| Self::try_from(u32::try_from(n).ok()?).ok())
                .ok_or_else(refuse),
            _ => Err(refuse()),
        }
    }
}

impl<const MIN: u32, const MAX: u32> JsonSchema for OrAuto<MIN, MAX> {
    fn schema_name() -> Cow<'static, str> {
        format!("Within{MIN}To{MAX}OrAuto").into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "anyOf": [
                { "type": "integer", "minimum": MIN, "maximum": MAX },
                { "const": AUTO }
            ]
        })
    }
}

/// The name of a theme's folder, or of one that comes with Kyubi (D880).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ThemeId(String);

impl ThemeId {
    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for ThemeId {
    /// Kyubi's own theme, which has every value (D880).
    fn default() -> Self {
        Self("kyubi".to_owned())
    }
}

/// What is wrong with a theme's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a theme's name is 1 to 32 of a-z, 0-9, - and _, and begins with a letter or a digit")]
pub struct NoThemeId;

impl TryFrom<String> for ThemeId {
    type Error = NoThemeId;

    fn try_from(id: String) -> Result<Self, NoThemeId> {
        if crate::theme::valid_theme_id(&id) {
            Ok(Self(id))
        } else {
            Err(NoThemeId)
        }
    }
}

impl From<ThemeId> for String {
    fn from(id: ThemeId) -> Self {
        id.0
    }
}

impl JsonSchema for ThemeId {
    fn schema_name() -> Cow<'static, str> {
        "ThemeId".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "pattern": crate::theme::THEME_ID })
    }
}

/// The theme a part of the look is taken from: a theme's name, or nothing
/// for the chosen theme (D881).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PartFrom(Option<ThemeId>);

impl PartFrom {
    /// The theme, or `None` for the chosen one.
    #[must_use]
    pub fn theme(&self) -> Option<&str> {
        self.0.as_ref().map(ThemeId::as_str)
    }
}

impl TryFrom<String> for PartFrom {
    type Error = NoThemeId;

    fn try_from(id: String) -> Result<Self, NoThemeId> {
        if id.is_empty() {
            Ok(Self(None))
        } else {
            ThemeId::try_from(id).map(|id| Self(Some(id)))
        }
    }
}

impl From<PartFrom> for String {
    fn from(from: PartFrom) -> Self {
        from.0.map_or_else(Self::new, Self::from)
    }
}

impl JsonSchema for PartFrom {
    fn schema_name() -> Cow<'static, str> {
        "PartFrom".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "pattern": "^([a-z0-9][a-z0-9_-]{0,31})?$" })
    }
}

/// Parts of the look taken from another theme than the chosen one (D880).
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "appearance.from")]
pub struct AppearanceFrom {
    /// # Light colours from
    /// The theme whose light colours are used, those of high contrast among
    /// them. Empty for the chosen theme's.
    #[setting(max_scope = "profile", keywords = ["theme", "mix", "colours", "light"])]
    pub light_colours: PartFrom,

    /// # Dark colours from
    /// The theme whose dark colours are used, those of high contrast among
    /// them. Empty for the chosen theme's.
    #[setting(max_scope = "profile", keywords = ["theme", "mix", "colours", "dark"])]
    pub dark_colours: PartFrom,

    /// # Shape from
    /// The theme whose corners, spacing, lines, shadows and focus border are
    /// used where you set none. Empty for the chosen theme's.
    #[setting(max_scope = "profile", keywords = ["theme", "mix", "corners", "spacing", "shadow"])]
    pub shape: PartFrom,

    /// # Icons from
    /// The theme whose icons, line thickness and emoji style are used where
    /// you set none. Empty for the chosen theme's.
    #[setting(max_scope = "profile", keywords = ["theme", "mix", "icons", "emoji"])]
    pub icons: PartFrom,

    /// # Fonts from
    /// The theme whose fonts are used where you set none. Empty for the
    /// chosen theme's.
    #[setting(max_scope = "profile", keywords = ["theme", "mix", "font", "typeface"])]
    pub fonts: PartFrom,

    /// # Window from
    /// The theme whose window effect, grain and use of the system's accent
    /// colour are used where you set none. Empty for the chosen theme's.
    #[setting(max_scope = "profile", keywords = ["theme", "mix", "window", "transparency", "mica", "blur", "grain"])]
    pub window: PartFrom,
}

impl AppearanceFrom {
    /// The theme that the user takes `taken` from, or `None` for what the
    /// chosen one says.
    #[must_use]
    pub fn theme(&self, taken: Taken) -> Option<&str> {
        let from = match taken {
            Taken::LightColours => &self.light_colours,
            Taken::DarkColours => &self.dark_colours,
            Taken::Of(Part::Shape) => &self.shape,
            Taken::Of(Part::Fonts) => &self.fonts,
            Taken::Of(Part::Icons) => &self.icons,
            Taken::Of(Part::Window) => &self.window,
        };
        from.theme()
    }
}

/// The name of a font family: one visible line of up to 64 characters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct FontName(String);

impl FontName {
    /// What `appearance.fonts.messages` says for the font of the interface.
    pub const INTERFACE: &str = "interface";

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether it means the font of the interface.
    #[must_use]
    pub fn is_interface(&self) -> bool {
        self.0.eq_ignore_ascii_case(Self::INTERFACE)
    }
}

/// What is wrong with a font's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a font's name is one line of 1 to 64 visible characters")]
pub struct NoFontName;

impl TryFrom<String> for FontName {
    type Error = NoFontName;

    fn try_from(name: String) -> Result<Self, NoFontName> {
        if (1..=64).contains(&name.chars().count()) && !name.chars().any(crate::theme::hides) {
            Ok(Self(name))
        } else {
            Err(NoFontName)
        }
    }
}

impl From<FontName> for String {
    fn from(name: FontName) -> Self {
        name.0
    }
}

impl JsonSchema for FontName {
    fn schema_name() -> Cow<'static, str> {
        "FontName".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "minLength": 1, "maxLength": 64 })
    }
}

/// The fonts Kyubi is drawn in, by the names your system lists them under,
/// or by the name of a folder in a theme that brings them. `system` is the
/// font your system uses itself. What you don't set comes from the theme
/// (D888, D1006, D1009, D1220).
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "appearance.fonts")]
pub struct AppearanceFonts {
    /// # Interface font
    /// The font of everything but code and Matrix IDs.
    #[setting(max_scope = "profile", keywords = ["theme", "font", "typeface", "text", "dyslexia"])]
    pub interface: FontName,

    /// # Messages font
    /// The font of messages and of the field you write them in. `interface`
    /// is the interface font, whichever that is.
    #[setting(max_scope = "profile", keywords = ["theme", "font", "typeface", "text", "timeline", "chat", "reading", "dyslexia"])]
    pub messages: FontName,

    /// # Code font
    /// The font of code, text files, Matrix IDs, addresses and keys. One
    /// whose characters all have the same width lines up best, and one that
    /// tells `l`, `I` and `1` apart, and `0` and `O`, shows a look-alike ID.
    #[setting(max_scope = "profile", keywords = ["theme", "font", "typeface", "monospace", "programming"])]
    pub code: FontName,

    /// # Font files from themes
    /// Which fonts that a theme brings may be used: `true` or `false` for
    /// each, by the SHA-256 of its files. Your system reads font files
    /// itself, so Kyubi asks before it uses one, and notes your answer here.
    /// Take a line out to be asked again.
    #[setting(max_scope = "application", merge = "deep-merge", keywords = ["theme", "font", "typeface", "trust", "ask"])]
    pub files: BTreeMap<String, bool>,
}

impl Default for AppearanceFonts {
    fn default() -> Self {
        Self {
            interface: FontName("Source Sans 3".to_owned()),
            messages: FontName(FontName::INTERFACE.to_owned()),
            code: FontName("Source Code Pro".to_owned()),
            files: BTreeMap::new(),
        }
    }
}

/// The line round a panel or a card (D1223).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Edges {
    /// No line.
    None,
    /// A faint one.
    #[default]
    Hairline,
    /// As strong a one as a button has.
    Solid,
}

/// How the navigator stands in the window (D1223).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum NavigatorStyle {
    /// As every other panel.
    #[default]
    Panel,
    /// On the window itself, without an edge or a colour of its own.
    Embedded,
    /// On a card of its own, where the other panels have no gaps either.
    Floating,
}

/// How what is chosen in a list is marked (D1223).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SelectionStyle {
    /// By the colour behind it.
    #[default]
    Fill,
    /// By a short bar in the accent colour at its start as well.
    Bar,
    /// By the colour behind it, with round ends.
    Pill,
    /// By the colour behind it and a line in the accent colour round it.
    Outline,
}

/// The look of tabs (D1223).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TabStyle {
    /// Kyubi's: a line in the room's colour over the one shown.
    #[default]
    Kyubi,
    /// As in Windows 11: the one shown grows out of the panel under it.
    Fluent,
    /// As in macOS: the one shown is a raised pill, and all fill the bar.
    Macos,
    /// As in GNOME: the one shown has a quiet ground, and all fill the bar.
    Adwaita,
    /// As in KDE: a line over the one shown, and a frame round it.
    Breeze,
}

/// The side of a tab that its button to close it is on (D1223).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TabCloseSide {
    /// The side the look of the tabs has it on.
    #[default]
    Auto,
    /// The left.
    Left,
    /// The right.
    Right,
}

/// How a panel that is dimmed is drawn (D1223).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DimStyle {
    /// It fades into its own ground.
    #[default]
    Fade,
    /// It lies in a shade of black.
    Shade,
}

/// The corners, spacing, lines and shadows of everything Kyubi draws. What
/// you don't set comes from the theme (D886, D1008).
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "appearance.shape")]
pub struct AppearanceShape {
    /// # Rounded corners
    /// How round the corners of buttons and fields are, from 0 for square
    /// ones to 32. Menus and small marks follow in proportion.
    #[setting(max_scope = "profile", keywords = ["theme", "corners", "radius", "round", "sharp", "square"])]
    pub corners: Within<0, 32, 5>,

    /// # Corners of panels
    /// How round the corners of panels with gaps between them, of tabs and
    /// of message cards are, from 0 to 32. `auto` is a little rounder than
    /// buttons.
    #[setting(max_scope = "profile", keywords = ["theme", "corners", "radius", "round", "square", "panel", "tab", "cards"])]
    pub panel_corners: OrAuto<0, 32>,

    /// # Round pictures of people
    /// Whether people's pictures are round, which tells a person from a room
    /// or a space. A direct chat with one other person counts as a person.
    /// Off, they have the corners of everything else.
    #[setting(max_scope = "profile", keywords = ["theme", "corners", "round", "square", "avatar", "picture"])]
    pub round_people: bool,

    /// # Spacing
    /// How much room rows and messages have above and below, in percent of
    /// the usual, from 50 to 200.
    #[setting(max_scope = "profile", keywords = ["theme", "density", "compact", "padding", "dense", "roomy"])]
    pub spacing: Within<50, 200, 100>,

    /// # Gaps between panels
    /// The space between panels, from 0, where a line divides them, to 40.
    #[setting(max_scope = "profile", keywords = ["theme", "gap", "cards", "floating"])]
    pub gaps: Within<0, 40, 0>,

    /// # Messages on cards
    /// Whether each message lies on a card of its own.
    #[setting(max_scope = "profile", keywords = ["theme", "cards", "floating", "bubble", "timeline"])]
    pub message_cards: bool,

    /// # Gaps between message cards
    /// The space between messages on cards, from 0 to 24.
    #[setting(max_scope = "profile", keywords = ["theme", "gap", "cards", "floating", "timeline"])]
    pub message_gaps: Within<0, 24, 6>,

    /// # Thickness of lines
    /// How thick the outlines of buttons, fields and panels are, and the
    /// lines between panels, from 0 for none to 6. A tick box and what marks
    /// the chosen one of several always have a line.
    #[setting(max_scope = "profile", keywords = ["theme", "border", "outline", "line"])]
    pub lines: Within<0, 6, 1>,

    /// # Outline of the focus
    /// How thick the outline is that marks the field with the keys, and in
    /// high contrast the row, from 0 for none to 6. `auto` is as thick as
    /// the other lines, and at least 1. With 0 only the caret tells you
    /// which field you type in.
    #[setting(max_scope = "profile", keywords = ["theme", "border", "outline", "line", "focus", "ring", "field"])]
    pub focus_line: OrAuto<0, 6>,

    /// # Shadows
    /// How far the shadow of a menu or a dialog reaches, from 0 for none to
    /// 64.
    #[setting(max_scope = "profile", keywords = ["theme", "shadow", "depth", "flat"])]
    pub shadows: Within<0, 64, 15>,

    /// # Shadows of panels
    /// How far the shadow of a panel reaches where there are gaps between
    /// them, from 0 for none to 64.
    #[setting(max_scope = "profile", keywords = ["theme", "shadow", "depth", "flat", "panel", "cards", "floating"])]
    pub panel_shadows: Within<0, 64, 0>,

    /// # Raised edges
    /// Whether buttons and panels have a light and a dark edge, as if they
    /// stood out, and fields one as if they were sunk in.
    #[setting(max_scope = "profile", keywords = ["theme", "bevel", "3d", "retro", "classic", "sunken"])]
    pub raised: bool,

    /// # Edges of panels
    /// The line round a panel where there are gaps between panels. The frame
    /// that marks the focused one is there all the same. In high contrast a
    /// theme can't leave the line out, and you can.
    #[setting(max_scope = "profile", keywords = ["theme", "border", "outline", "line", "panel", "card", "stroke"])]
    pub panel_borders: Edges,

    /// # Edges of message cards
    /// The line round a message that lies on a card.
    #[setting(max_scope = "profile", keywords = ["theme", "border", "outline", "line", "cards", "stroke", "timeline"])]
    pub card_borders: Edges,

    /// # Space in message cards
    /// The room between the edge of a message's card and what is in it, from
    /// 4 to 24.
    #[setting(max_scope = "profile", keywords = ["theme", "padding", "space", "cards", "density", "timeline"])]
    pub card_padding: Within<4, 24, 10>,

    /// # Navigator
    /// Whether the navigator is a panel like the others, lies on the window
    /// itself, or floats on a card of its own.
    #[setting(max_scope = "profile", keywords = ["theme", "sidebar", "rooms", "border", "floating", "glass", "borderless"])]
    pub navigator_style: NavigatorStyle,

    /// # Mark of the chosen row
    /// How the chosen room, setting or other row of a list is marked.
    #[setting(max_scope = "profile", keywords = ["theme", "selection", "selected", "active", "highlight", "indicator", "pill", "rooms"])]
    pub selection_style: SelectionStyle,

    /// # Second outline of the focus
    /// Whether the field with the keys has a second outline inside the
    /// first, in the colour of its ground, so that one of the two stands out
    /// on anything.
    #[setting(max_scope = "profile", keywords = ["theme", "border", "outline", "focus", "ring", "double", "field"])]
    pub focus_line_double: bool,

    /// # Line under the window bar
    /// Whether a line divides the window bar from what is under it.
    #[setting(max_scope = "profile", keywords = ["theme", "title bar", "border", "line", "divider", "separator"])]
    pub window_bar_line: bool,

    /// # Look of tabs
    /// Whether tabs look as Kyubi has them, or as those of a system do.
    #[setting(max_scope = "profile", keywords = ["theme", "tabs", "windows", "macos", "gnome", "kde"])]
    pub tab_style: TabStyle,

    /// # Side of a tab's close button
    /// `auto` is the left for tabs as in macOS, and the right for others.
    #[setting(max_scope = "profile", keywords = ["theme", "tabs", "close", "left", "right", "button"])]
    pub tab_close_side: TabCloseSide,

    /// # How dimmed panels look
    /// Whether the panels that `interface.panels.focus_mark` dims fade or lie in a
    /// shade.
    #[setting(max_scope = "profile", keywords = ["theme", "dim", "focus", "fade", "shade", "smoke", "scrim"])]
    pub dim_style: DimStyle,

    /// # Strength of dimming
    /// How much dimmed panels fade or are shaded, in percent, from 0 to 80.
    #[setting(max_scope = "profile", keywords = ["theme", "dim", "focus", "fade", "shade", "smoke", "scrim", "opacity"])]
    pub dim_strength: Within<0, 80, 35>,

    /// # Shade behind dialogs
    /// How much black lies over the window while a dialog is open, in
    /// percent, from 0 for none to 80.
    #[setting(max_scope = "profile", keywords = ["theme", "dialog", "modal", "backdrop", "shade", "smoke", "scrim", "dim"])]
    pub dialog_shade: Within<0, 80, 0>,
}

impl Default for AppearanceShape {
    fn default() -> Self {
        Self {
            corners: Within::default(),
            panel_corners: OrAuto::Auto,
            round_people: true,
            spacing: Within::default(),
            gaps: Within::default(),
            message_cards: false,
            message_gaps: Within::default(),
            lines: Within::default(),
            focus_line: OrAuto::Auto,
            shadows: Within::default(),
            panel_shadows: Within::default(),
            raised: false,
            panel_borders: Edges::default(),
            card_borders: Edges::default(),
            card_padding: Within::default(),
            navigator_style: NavigatorStyle::default(),
            selection_style: SelectionStyle::default(),
            focus_line_double: false,
            window_bar_line: true,
            tab_style: TabStyle::default(),
            tab_close_side: TabCloseSide::default(),
            dim_style: DimStyle::default(),
            dim_strength: Within::default(),
            dialog_shade: Within::default(),
        }
    }
}

/// Whether something is done where the system's settings ask for it, or
/// whatever they say (D1220).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum FollowSystem {
    /// As the system says.
    #[default]
    System,
    /// Always.
    On,
    /// Never.
    Off,
}

/// How scroll bars show (D1220).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ScrollBars {
    /// As the system shows its own.
    #[default]
    System,
    /// Only when they are needed, and then they go.
    Overlay,
    /// Always.
    Always,
}

/// What your system's settings ask of every program, and whether Kyubi
/// does it (D1220). High contrast is
/// `appearance.colours.contrast`.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "appearance.accessibility")]
pub struct AppearanceAccessibility {
    /// # Less motion
    /// Whether scrolling, the network map and everything else that moves by
    /// itself holds still. Animated pictures then wait for a press.
    #[setting(max_scope = "profile", keywords = ["accessibility", "animation", "reduce motion", "vestibular", "effects", "gif"])]
    pub reduce_motion: FollowSystem,

    /// # Less transparency
    /// Whether the window and menus are solid and no picture lies behind
    /// them. `on` counts even against an effect or an opacity of your own.
    /// With `system`, your own still counts and a theme's doesn't.
    #[setting(max_scope = "profile", keywords = ["accessibility", "transparency", "transparent", "reduce transparency", "solid", "opaque", "blur", "mica"])]
    pub reduce_transparency: FollowSystem,

    /// # Follow the system's text size
    /// Whether Kyubi grows with the text size of the system's settings. It
    /// multiplies the zoom.
    #[setting(max_scope = "profile", keywords = ["accessibility", "text size", "font size", "scale", "larger", "zoom"])]
    pub follow_text_scale: bool,

    /// # Scroll bars
    /// Whether scroll bars show as the system's do, only when they are
    /// needed, or always.
    #[setting(max_scope = "profile", keywords = ["accessibility", "scrollbar", "scroll", "overlay", "hide"])]
    pub scrollbars: ScrollBars,

    /// # Don't tell things apart by colour alone
    /// Whether a count of unread messages with a mention among them has an
    /// `@` in front, which its colour alone says otherwise.
    #[setting(max_scope = "profile", keywords = ["accessibility", "colour blind", "color blind", "differentiate", "shapes", "mention", "badge"])]
    pub differentiate_without_colour: FollowSystem,

    /// # Use the contrast theme's colours
    /// Whether a theme that asks for your system's colours gets those of the
    /// contrast theme you chose in Windows, exactly as they are, while Kyubi
    /// is in high contrast. Off, it has its own colours there.
    #[setting(max_scope = "profile", keywords = ["accessibility", "high contrast", "contrast theme", "colour", "windows"])]
    pub contrast_theme_colours: bool,
}

impl Default for AppearanceAccessibility {
    /// D1220: each follows the system.
    fn default() -> Self {
        Self {
            reduce_motion: FollowSystem::default(),
            reduce_transparency: FollowSystem::default(),
            follow_text_scale: true,
            scrollbars: ScrollBars::default(),
            differentiate_without_colour: FollowSystem::default(),
            contrast_theme_colours: true,
        }
    }
}

/// What is seen through the window (D884, D1008).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WindowEffect {
    /// Nothing.
    #[default]
    Solid,
    /// Mica of Windows 11, which has the colours of your wallpaper. A blur
    /// where the system has none.
    Mica,
    /// The darker Mica that Windows 11 draws behind tabs. A blur where the
    /// system has none.
    MicaAlt,
    /// Acrylic of Windows, which is a blur.
    Acrylic,
    /// Vibrancy of macOS, which is a blur on macOS and Linux, and Mica on
    /// Windows 11.
    Vibrancy,
    /// Liquid Glass of macOS. Kyubi can't draw it yet, so it is what
    /// `vibrancy` is.
    LiquidGlass,
    /// What is behind the window, blurred, where the system can do it.
    Blur,
    /// What is behind the window, as it is.
    Clear,
}

/// How a picture behind the window fits it (D1004).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PictureFit {
    /// It fills the window, and is cut where it is too long.
    #[default]
    Fill,
    /// It is repeated at its own size.
    Tile,
}

/// Whose look the window's own buttons have (D1223).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ControlsStyle {
    /// Kyubi's own, in the theme's colours.
    #[default]
    Theme,
    /// That of your system.
    System,
    /// As in Windows 11.
    Fluent,
    /// The three lights of macOS.
    Macos,
    /// As in GNOME.
    Adwaita,
    /// As in KDE.
    Breeze,
}

/// Where the window's own buttons are (D1223).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ControlsPlacement {
    /// Where your system has them.
    #[default]
    System,
    /// All at the left.
    Left,
    /// All at the right.
    Right,
    /// Nowhere.
    None,
}

/// Where the header of a room that is alone in the window is (D1223).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum HeaderMerge {
    /// Under the window bar.
    #[default]
    Separate,
    /// In the window bar, where it has room.
    Unified,
}

/// Who draws the top of the window (D1223).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WindowFrame {
    /// Kyubi, with the window's buttons in its own bar.
    #[default]
    Integrated,
    /// The system, in a title bar above Kyubi's.
    System,
}

/// What the window is made of. What you don't set comes from the theme
/// (D884, D1000 to D1002, D1008).
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "appearance.window")]
pub struct AppearanceWindow {
    /// # See-through window
    /// What shows through the parts of the window that are not solid. Your
    /// own choice counts even where your system's transparency is off, and a
    /// theme's doesn't.
    #[setting(max_scope = "profile", keywords = ["theme", "transparency", "transparent", "mica", "acrylic", "blur", "glass", "wallpaper", "vibrancy", "clear"])]
    pub effect: WindowEffect,

    /// # Opacity
    /// How much of the theme's colour covers what shows through, in percent.
    /// This is for the window bar and the status bar, and for the parts
    /// below that say `auto`.
    #[setting(max_scope = "profile", keywords = ["theme", "transparency", "transparent", "opacity", "alpha"])]
    pub opacity: Within<0, 100, 80>,

    /// # Opacity of the navigator
    /// In percent. `auto` is that of the bars.
    #[setting(max_scope = "profile", keywords = ["theme", "transparency", "transparent", "opacity", "alpha", "rooms"])]
    pub navigator_opacity: OrAuto<0, 100>,

    /// # Opacity of messages
    /// In percent, for messages and every other panel. `auto` is that of the
    /// bars over a picture, and solid without one.
    #[setting(max_scope = "profile", keywords = ["theme", "transparency", "transparent", "opacity", "alpha", "panel", "timeline"])]
    pub messages_opacity: OrAuto<0, 100>,

    /// # Opacity of cards
    /// In percent, for what lies on a panel in a colour of its own: fields,
    /// cards, code and marked rows. `auto` is solid.
    #[setting(max_scope = "profile", keywords = ["theme", "transparency", "transparent", "opacity", "alpha", "field", "code"])]
    pub cards_opacity: OrAuto<0, 100>,

    /// # Opacity of menus
    /// In percent, for menus, dialogs, tooltips and a dock that lies over
    /// the messages. `auto` is solid. What is under a menu is never blurred,
    /// so its text stays sharp there. Your own number counts even where your
    /// system's transparency is off, and a theme's doesn't.
    #[setting(max_scope = "profile", keywords = ["theme", "transparency", "transparent", "opacity", "alpha", "menu", "dialog", "popup", "overlay", "tooltip"])]
    pub overlays_opacity: OrAuto<0, 100>,

    /// # Keep text readable
    /// Covers more than the opacity says where text could be lost on what is
    /// behind the window, and draws less grain. On a see-through panel that
    /// often leaves no room for a grain. Security marks stay readable either
    /// way.
    #[setting(max_scope = "profile", keywords = ["theme", "transparency", "contrast", "legible", "opacity"])]
    pub keep_readable: bool,

    /// # Also in high contrast
    /// Whether the effect, the picture, the grain, see-through menus and the
    /// system's own colours are there in high contrast too. The window is
    /// solid and plain there otherwise.
    #[setting(max_scope = "profile", keywords = ["theme", "transparency", "contrast", "accessibility", "picture", "grain"])]
    pub in_high_contrast: bool,

    /// # Grain
    /// How strong a fine grain, like that of paper, lies on the panels, from
    /// 0 for none to 100.
    #[setting(max_scope = "profile", keywords = ["theme", "grain", "noise", "paper", "texture"])]
    pub grain: Within<0, 100, 0>,

    /// # Picture
    /// A picture behind everything in the window: the path of a file, or in
    /// a theme the name of one in its `images` folder. `none` is no picture,
    /// and empty is the theme's. Nothing else shows through a window with
    /// one.
    #[setting(max_scope = "profile", keywords = ["theme", "background", "image", "photo", "wallpaper", "pattern"])]
    pub picture: String,

    /// # How the picture fits
    /// Whether the picture fills the window or is repeated.
    #[setting(max_scope = "profile", keywords = ["theme", "background", "image", "tile", "repeat", "pattern", "cover"])]
    pub picture_fit: PictureFit,

    /// # Look of the window's buttons
    /// Whether the buttons that minimize, maximize and close the window look
    /// as the theme has them, as your system's do, or as another system's.
    #[setting(max_scope = "profile", keywords = ["theme", "title bar", "close", "minimize", "maximize", "traffic lights", "caption", "controls"])]
    pub controls_style: ControlsStyle,

    /// # Place of the window's buttons
    /// `system` is where your system has them, on Linux as your desktop's
    /// settings say. With `none` the window has none, and keys, the menu of
    /// Kyubi's mark and your system still close it.
    #[setting(max_scope = "profile", keywords = ["theme", "title bar", "close", "minimize", "maximize", "left", "right", "hide", "controls"])]
    pub controls_placement: ControlsPlacement,

    /// # Header in the window bar
    /// Whether the header of a room that is alone in the window stands in
    /// the window bar, which saves a row.
    #[setting(max_scope = "profile", keywords = ["theme", "title bar", "header", "unified", "toolbar", "compact", "merge"])]
    pub header_merge: HeaderMerge,

    /// # Kyubi's name
    /// Whether the window bar says "Kyubi" beside its mark, where it has
    /// room.
    #[setting(max_scope = "profile", keywords = ["theme", "title bar", "name", "logo", "brand", "title"])]
    pub show_app_name: bool,

    /// # Title bar
    /// Whether Kyubi draws the top of the window or your system puts a title
    /// bar of its own there. On Windows and macOS a change counts for
    /// windows that open later. Some Linux desktops offer none.
    #[setting(max_scope = "profile", keywords = ["title bar", "decorations", "frame", "csd", "ssd", "native", "window manager"])]
    pub frame: WindowFrame,
}

impl Default for AppearanceWindow {
    fn default() -> Self {
        Self {
            effect: WindowEffect::default(),
            opacity: Within::default(),
            navigator_opacity: OrAuto::Auto,
            messages_opacity: OrAuto::Auto,
            cards_opacity: OrAuto::Auto,
            overlays_opacity: OrAuto::Auto,
            keep_readable: true,
            in_high_contrast: false,
            grain: Within::default(),
            picture: String::new(),
            picture_fit: PictureFit::default(),
            controls_style: ControlsStyle::default(),
            controls_placement: ControlsPlacement::default(),
            header_merge: HeaderMerge::default(),
            show_app_name: true,
            frame: WindowFrame::default(),
        }
    }
}

/// Colours that win over every theme's, by the names a theme file has
/// (D880).
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "appearance.custom")]
pub struct AppearanceCustom {
    /// # Light
    /// Colours of the light look, such as `"accent": "#0d6a6d"`.
    #[setting(max_scope = "profile", merge = "deep-merge", keywords = ["theme", "colour", "custom"])]
    pub light: Scheme,

    /// # Dark
    /// Colours of the dark look, such as `"accent": "#5bc7c5"`.
    #[setting(max_scope = "profile", merge = "deep-merge", keywords = ["theme", "colour", "custom"])]
    pub dark: Scheme,

    /// # Light, high contrast
    /// Colours of the light look in high contrast.
    #[setting(max_scope = "profile", merge = "deep-merge", keywords = ["theme", "colour", "custom", "accessibility"])]
    pub light_high_contrast: Scheme,

    /// # Dark, high contrast
    /// Colours of the dark look in high contrast.
    #[setting(max_scope = "profile", merge = "deep-merge", keywords = ["theme", "colour", "custom", "accessibility"])]
    pub dark_high_contrast: Scheme,
}

/// What a count of unread messages is drawn in while none of them is a
/// mention (D1146).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum UnreadCounts {
    /// The colour of the dot that stands there for other unread messages.
    #[default]
    Dot,
    /// The colour of a count with a mention among it.
    Mention,
}

/// What reading in one account does in the profile's other accounts that have
/// the same messages (D1249).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ReadTogether {
    /// Nothing: each account is read by itself.
    Off,
    /// They count as read there too, on this computer. No homeserver is told.
    #[default]
    Local,
    /// Also, the other account's homeserver is told by a private read receipt,
    /// some seconds later. It learns when you read, and two accounts on one
    /// homeserver can be told to belong together by it. An account whose
    /// `privacy.activity.read_receipts` sends no receipts sends none for this either.
    Private,
}

/// Whose invitations to a room show a desktop notification (D1248).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum InviteNotices {
    /// Everybody's.
    All,
    /// Those of people you have a direct chat with, in the account they
    /// invite.
    #[default]
    Known,
    /// Nobody's.
    None,
}

/// What a direct chat's count of unread messages is drawn in (D1245).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DirectCounts {
    /// The colour of a count with a mention among it, in every place that
    /// counts the chat.
    #[default]
    Mention,
    /// That of other rooms' counts (`appearance.colours.unread_counts`).
    Same,
}

/// Which colours of the system's are used (D1221).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SystemColours {
    /// Those the theme asks for.
    #[default]
    Theme,
    /// Those, and the accent colour in every theme.
    Accent,
    /// None.
    Off,
}

/// The theme, and what of it follows the system.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "appearance.colours")]
pub struct Appearance {
    /// # Colour mode
    /// Whether Kyubi is light, dark, or follows the system.
    #[setting(max_scope = "profile", keywords = ["theme", "dark", "light"])]
    pub mode: AppearanceMode,

    /// # Theme
    /// The theme Kyubi is drawn in: one that comes with Kyubi, or one of
    /// your own, by the name of its folder under `themes`.
    #[setting(max_scope = "profile", keywords = ["theme", "colours", "look", "skin", "gruvbox", "nord", "catppuccin", "solarized"])]
    pub theme: ThemeId,

    /// # The system's colours
    /// Whether a theme that asks for colours of your system's gets them, such
    /// as the accent colour you chose there. `accent` draws the accent, links
    /// and the focus ring in that colour in every theme, and `off` uses none
    /// of them. A colour of your own always counts, and every one is made
    /// readable.
    #[setting(max_scope = "profile", keywords = ["theme", "accent", "colour", "system", "windows", "macos", "gnome", "kde"])]
    pub system: SystemColours,

    /// # Contrast
    /// Whether the light and dark themes are the high-contrast ones: text at
    /// 7:1 or more against what it is on, stronger borders, nothing drawn
    /// faint, no colours a sender chose, and hidden spoilers with a label.
    #[setting(max_scope = "profile", keywords = ["high contrast", "accessibility", "theme", "vision", "legible"])]
    pub contrast: Contrast,

    /// # Colour of unread counts
    /// The colour of a count of unread messages while none of them mentions
    /// you: the unread dot's, or the one that counts with a mention always
    /// have.
    #[setting(max_scope = "profile", keywords = ["badge", "counter", "number", "unread", "mention", "colour", "dot"])]
    pub unread_counts: UnreadCounts,

    /// # Direct chats' unread counts
    /// Whether the count of a direct chat always has the colour of a count
    /// with a mention, or that of other rooms. It changes nothing about what
    /// notifies you.
    #[setting(max_scope = "profile", keywords = ["badge", "counter", "number", "unread", "mention", "colour", "direct", "dm", "private"])]
    pub direct_counts: DirectCounts,
}

impl Default for Appearance {
    /// D117 and D120: the palette grows where the theme allows it. D1040:
    /// scrolling is smooth.
    fn default() -> Self {
        Self {
            mode: AppearanceMode::default(),
            theme: ThemeId::default(),
            system: SystemColours::default(),
            contrast: Contrast::default(),
            unread_counts: UnreadCounts::default(),
            direct_counts: DirectCounts::default(),
        }
    }
}

/// How large everything is drawn.
#[derive(Setting, Debug, Clone, PartialEq, Eq, Default)]
#[setting(group = "appearance.size")]
pub struct InterfaceSize {
    /// How large everything in the window is drawn, in percent of its usual
    /// size: text, icons, pictures and the space between them.
    #[setting(max_scope = "profile", keywords = ["zoom", "scale", "size", "font", "text", "larger", "smaller"])]
    pub zoom: Zoom,
}

/// Emoji and the icons of buttons.
#[derive(Setting, Debug, Clone, PartialEq, Eq, Default)]
#[setting(group = "appearance.icons")]
pub struct Icons {
    /// # Emoji style
    /// The face emoji are drawn in: the system's own, or the bundled
    /// Blobmoji, Noto, OpenMoji or Twemoji.
    #[setting(max_scope = "profile", keywords = ["emoji", "twemoji", "openmoji", "noto", "blobmoji", "flags"])]
    pub emoji: EmojiStyle,

    /// # Icon line thickness
    /// How thick the lines of the icons are, in percent of how the icon set
    /// draws them: 100 is Lucide's own thickness.
    #[setting(max_scope = "profile", keywords = ["icon", "stroke", "width", "weight", "thick", "thin", "bold", "lucide"])]
    pub stroke: IconStroke,
}

/// The panels of the window.
#[derive(Setting, Debug, Clone, PartialEq, Eq, Default)]
#[setting(group = "interface.panels")]
pub struct Panels {
    /// # How the focused panel stands out
    /// What tells the panel your keys go to from the others beside it: a
    /// border while the window is split, or the others dimmed.
    #[setting(max_scope = "profile", keywords = ["focus", "border", "frame", "colour"])]
    pub focus_mark: FocusMark,

    /// # Width of pages
    /// How wide settings, lists and facts run in a panel, such as where you
    /// manage a room or look at a person, from 320 to 4000. `auto` fills the
    /// panel. Messages always do.
    #[setting(max_scope = "profile", keywords = ["width", "wide", "narrow", "column", "margin", "panel", "manage", "info"])]
    pub page_width: OrAuto<320, 4000>,
}

/// The bar at the foot of the window (D420).
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "interface.status_bar")]
pub struct StatusBar {
    /// # Show the status bar
    /// Hidden, it still appears while it has a message, such as why
    /// something was refused.
    #[setting(max_scope = "profile", keywords = ["status", "bar", "hide", "bottom"])]
    pub shown: bool,
    /// # Show keys
    /// A few keys that lead on from where the keyboard is.
    #[setting(max_scope = "profile", keywords = ["status", "bar", "keys", "shortcuts", "hints"])]
    pub keys: bool,
    /// # Show the log button
    /// A button that shows the log and hides it again.
    #[setting(max_scope = "profile", keywords = ["status", "bar", "log", "viewer", "button"])]
    pub log: bool,
    /// # Show the tasks button
    /// A button that shows the tasks and hides them again, with
    /// how many go on.
    #[setting(max_scope = "profile", keywords = ["status", "bar", "tasks", "background", "progress", "button"])]
    pub tasks: bool,
    /// # Show accounts
    /// Each account, with its state when it is not connected.
    #[setting(max_scope = "profile", keywords = ["status", "bar", "accounts", "connection"])]
    pub accounts: bool,
    /// # Keep messages
    /// A message stays until it is dismissed or another takes its place.
    /// Off, it leaves after 6 to 20 seconds, by its length; what failed
    /// always stays.
    #[setting(max_scope = "profile", keywords = ["status", "bar", "message", "timeout", "time limit"])]
    pub keep_messages: bool,
}

impl Default for StatusBar {
    fn default() -> Self {
        Self {
            shown: true,
            keys: true,
            log: true,
            tasks: true,
            accounts: true,
            keep_messages: false,
        }
    }
}

/// Which elements take the colour Kyubi gives the account, room or space
/// they name, the same in every theme. Off, an element keeps the theme's
/// colour, and a fallback avatar its initials on a plain tile; an account's
/// element is never coloured by the account's place in the list (D140).
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "appearance.identity_colours")]
pub struct IdentityColours {
    /// # More identity colours
    /// Whether the theme's few identity colours grow to as many as it
    /// allows, so that fewer people, rooms and spaces share one. Off, the
    /// theme's anchors are the whole palette.
    #[setting(max_scope = "profile", keywords = ["identity", "palette", "colour", "expand"])]
    pub expand_palette: bool,

    /// Every fallback avatar: what stands for a person, a room, a space or
    /// an account without a picture, wherever it is drawn.
    #[setting(max_scope = "profile", keywords = ["avatar", "initials", "person", "room", "space", "account", "colour"])]
    pub avatars: bool,
    /// The dot on an account that has a room or another view open, in the
    /// account rail, where `interface.navigator.open_account_dot` shows it.
    #[setting(max_scope = "profile", keywords = ["account", "open", "panel", "dot", "colour"])]
    pub account_rail_open_panel: bool,
    /// The mark under the chosen account in the account rail.
    #[setting(max_scope = "profile", keywords = ["account", "indicator", "colour"])]
    pub account_rail_indicator: bool,
    /// The mark beside the chosen space in the space rail.
    #[setting(max_scope = "profile", keywords = ["space", "indicator", "colour"])]
    pub space_rail_indicator: bool,
    /// The dot on a space with an unread room, in the space rail. A
    /// mention's dot keeps the highlight colour.
    #[setting(max_scope = "profile", keywords = ["space", "unread", "dot", "colour"])]
    pub space_rail_unread: bool,
    /// The space's name at the top of the room list.
    #[setting(max_scope = "profile", keywords = ["space", "name", "colour"])]
    pub room_list_space_name: bool,
    /// A subspace's name in the room list.
    #[setting(max_scope = "profile", keywords = ["subspace", "name", "colour"])]
    pub room_list_subspace_name: bool,
    /// A room's name in the room list.
    #[setting(max_scope = "profile", keywords = ["room", "name", "colour"])]
    pub room_list_name: bool,
    /// The mark beside the open room in the room list.
    #[setting(max_scope = "profile", keywords = ["room", "indicator", "colour"])]
    pub room_list_indicator: bool,
    /// The dot on an unread room, in the room list and on its tab, and on a
    /// folded subspace with one. A mention's dot keeps the highlight colour.
    #[setting(max_scope = "profile", keywords = ["room", "unread", "activity", "dot", "colour"])]
    pub room_list_unread: bool,
    /// A room's name on its tab.
    #[setting(max_scope = "profile", keywords = ["tab", "name", "colour"])]
    pub tab_name: bool,
    /// The mark over the active tab.
    #[setting(max_scope = "profile", keywords = ["tab", "indicator", "colour"])]
    pub tab_indicator: bool,
    /// The second half of that mark, where the tabs of a group are of more
    /// than one account: the account's.
    #[setting(max_scope = "profile", keywords = ["tab", "account", "indicator", "colour"])]
    pub tab_account_indicator: bool,
    /// The room's name in its title bar.
    #[setting(max_scope = "profile", keywords = ["title", "name", "colour"])]
    pub title_bar_name: bool,
    /// The accent bar down the left of the room's title bar.
    #[setting(max_scope = "profile", keywords = ["title", "accent", "bar", "colour"])]
    pub title_bar_accent: bool,
    /// The accent bar down the left of the composer, in the account's
    /// colour.
    #[setting(max_scope = "profile", keywords = ["composer", "accent", "bar", "colour"])]
    pub composer_accent: bool,
    /// The account's user ID in the composer's placeholder text.
    #[setting(max_scope = "profile", keywords = ["composer", "placeholder", "colour"])]
    pub composer_user_id: bool,
    /// The room's address in the composer's placeholder text.
    #[setting(max_scope = "profile", keywords = ["composer", "placeholder", "alias", "colour"])]
    pub composer_room_alias: bool,
    /// People's display names in the timeline.
    #[setting(max_scope = "profile", keywords = ["sender", "name", "colour"])]
    pub timeline_names: bool,
    /// The pills of @-mentions in messages.
    #[setting(max_scope = "profile", keywords = ["mention", "pill", "colour"])]
    pub timeline_mentions: bool,
    /// The names of people, rooms and spaces in the lines that say what
    /// changed in a room, such as who joined or which space it was put in.
    /// `at-hand` colours them while the pointer is on the line or the
    /// selection rests on it, so that they don't draw the eye away from the
    /// messages.
    #[setting(max_scope = "profile", keywords = ["event", "change", "join", "name", "hover", "colour"])]
    pub change_names: ChangeNames,
    /// The swatch beside an account's tag or ID in lists and headers.
    #[setting(max_scope = "profile", keywords = ["account", "marker", "swatch", "colour"])]
    pub account_marker: bool,
}

impl Default for IdentityColours {
    /// Everything but the composer's placeholder text, which keeps its dim
    /// grey (D116).
    fn default() -> Self {
        Self {
            avatars: true,
            account_rail_open_panel: true,
            account_rail_indicator: true,
            space_rail_indicator: true,
            space_rail_unread: true,
            room_list_space_name: true,
            room_list_subspace_name: true,
            room_list_name: true,
            room_list_indicator: true,
            room_list_unread: true,
            tab_name: true,
            tab_indicator: true,
            tab_account_indicator: true,
            title_bar_name: true,
            title_bar_accent: true,
            composer_accent: true,
            composer_user_id: false,
            composer_room_alias: false,
            timeline_names: true,
            timeline_mentions: true,
            change_names: ChangeNames::default(),
            account_marker: true,
            expand_palette: true,
        }
    }
}

/// The keys kyubi starts from, each choice complete by itself (D566).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum KeymapPreset {
    /// Single chords for panels and tabs, and one-letter keys for rooms and
    /// messages outside text.
    #[default]
    Kyubi,
    /// Arrow keys and the usual shortcuts of desktop applications.
    Standard,
    /// Vim's keys everywhere, and its Insert, Normal and Visual modes in the
    /// message field. The chords are the Kyubi preset's.
    Vim,
}

/// Which keys there are. Apart from [`Keyboard`], because the keymap is read
/// before any window has a profile.
#[derive(Setting, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[setting(group = "controls.keyboard", order = 1)]
pub struct Keymap {
    /// # Keymap preset
    /// The keyboard shortcuts Kyubi starts from. Your own keymap file is
    /// applied over them.
    #[setting(max_scope = "application", keywords = ["keys", "bindings", "shortcuts", "vim", "vi", "modal", "normal", "insert"])]
    pub preset: KeymapPreset,
}

/// What tests written before D566 call the choices, until none does
/// (TODO.md, "The last tests that name the keymaps of before D566").
#[doc(hidden)]
impl Keymap {
    pub const fn plain(preset: KeymapPreset) -> Self {
        Self { preset }
    }

    pub const fn vim(_: KeymapPreset) -> Self {
        Self::plain(KeymapPreset::Vim)
    }
}

#[doc(hidden)]
impl KeymapPreset {
    #[expect(
        non_upper_case_globals,
        reason = "the tests name it as the variant it was"
    )]
    pub const VimLike: Self = Self::Vim;
}

impl From<KeymapPreset> for Keymap {
    fn from(preset: KeymapPreset) -> Self {
        Self { preset }
    }
}

/// How long the first keys of a sequence wait before the keys that can
/// follow are listed, in milliseconds: from 0 to 900.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct WhichKeyDelay(u32);

impl WhichKeyDelay {
    /// At once.
    const MIN: u32 = 0;
    /// Less than the second after which GPUI gives up a sequence whose keys
    /// so far are bound themselves: later, the list would never show for it.
    const MAX: u32 = 900;

    /// The delay in milliseconds.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl Default for WhichKeyDelay {
    fn default() -> Self {
        Self(300)
    }
}

impl TryFrom<u32> for WhichKeyDelay {
    type Error = OutOfBounds;

    fn try_from(value: u32) -> Result<Self, OutOfBounds> {
        if (Self::MIN..=Self::MAX).contains(&value) {
            Ok(Self(value))
        } else {
            Err(OutOfBounds {
                min: Self::MIN,
                max: Self::MAX,
            })
        }
    }
}

impl From<WhichKeyDelay> for u32 {
    fn from(value: WhichKeyDelay) -> Self {
        value.0
    }
}

impl JsonSchema for WhichKeyDelay {
    fn schema_name() -> Cow<'static, str> {
        "WhichKeyDelay".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "integer", "minimum": Self::MIN, "maximum": Self::MAX })
    }
}

/// What helps with the keys.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "controls.keyboard", order = 2)]
pub struct Keyboard {
    /// # Hint letters
    /// The letters hint mode (`secondary-j`) labels targets with, in the
    /// order it uses them. It needs at least two different letters; with
    /// fewer, hint mode does not start.
    #[setting(max_scope = "profile", keywords = ["hint", "labels", "vimium"])]
    pub hint_alphabet: String,
    /// # Show keys while a modifier is held
    /// Hold `ctrl`, `alt` or `cmd` to see, on everything on screen that has
    /// a key with it, which key that is.
    #[setting(max_scope = "profile", keywords = ["badges", "shortcuts", "hints", "modifier"])]
    pub key_badges: bool,
    /// # Delay before the keys show
    /// How many milliseconds the modifier is held before its keys show,
    /// from 0, which shows them at once, to 5000.
    #[setting(max_scope = "profile", keywords = ["badges", "shortcuts", "hints", "modifier"])]
    pub key_badges_delay_ms: BadgeDelay,
    /// # Delay of the key list
    /// How long Kyubi waits after the first keys of a sequence, in
    /// milliseconds, before it lists the keys that can follow. At 0 the list
    /// shows at once.
    #[setting(max_scope = "profile", keywords = ["which-key", "pending", "chord", "sequence", "delay"])]
    pub which_key_delay: WhichKeyDelay,
}

impl Default for Keyboard {
    fn default() -> Self {
        Self {
            hint_alphabet: "asdfghjklqwertyuiop".to_owned(),
            key_badges: true,
            key_badges_delay_ms: BadgeDelay::default(),
            which_key_delay: WhichKeyDelay::default(),
        }
    }
}

/// What the wheel does.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "controls.mouse")]
pub struct Mouse {
    /// # Smooth scrolling
    /// The mouse wheel and jumps to a message glide instead of being there
    /// at once. Off by itself while the system asks for less motion.
    #[setting(max_scope = "profile", keywords = ["scroll", "wheel", "mouse", "animation", "motion", "glide", "jump"])]
    pub smooth_scrolling: bool,

    /// # Fast scrolling
    /// How many times faster everything scrolls while `alt` is held, from
    /// 1 to 20.
    #[setting(max_scope = "profile", keywords = ["wheel", "scroll", "speed", "alt"])]
    pub fast_scroll: ScrollFactor,
    /// # Wheel speed
    /// How far the wheel scrolls, in percent, from 10 to 1000. At 100 it
    /// goes as far as in a browser. The number of lines is the system's. A
    /// touchpad has its own way.
    #[setting(max_scope = "profile", keywords = ["wheel", "scroll", "speed", "lines", "distance"])]
    pub wheel_speed: WheelSpeed,
    /// # Zoom with the wheel
    /// Scrolling with `ctrl` held, or `cmd` on macOS, draws everything
    /// larger or smaller.
    #[setting(max_scope = "profile", keywords = ["wheel", "scroll", "zoom", "ctrl"])]
    pub wheel_zoom: bool,
}

impl Default for Mouse {
    fn default() -> Self {
        Self {
            fast_scroll: ScrollFactor::default(),
            wheel_speed: WheelSpeed::default(),
            wheel_zoom: true,
            smooth_scrolling: true,
        }
    }
}

/// How long a modifier is held before its keys show, in milliseconds: from
/// 0, at once, to 5000 (D861).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct BadgeDelay(u32);

impl BadgeDelay {
    /// The least value.
    pub const MIN: u32 = 0;
    /// The greatest value.
    pub const MAX: u32 = 5000;

    /// The delay in milliseconds.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl Default for BadgeDelay {
    /// Half a second (D861).
    fn default() -> Self {
        Self(500)
    }
}

impl TryFrom<u32> for BadgeDelay {
    type Error = OutOfBounds;

    fn try_from(value: u32) -> Result<Self, OutOfBounds> {
        if (Self::MIN..=Self::MAX).contains(&value) {
            Ok(Self(value))
        } else {
            Err(OutOfBounds {
                min: Self::MIN,
                max: Self::MAX,
            })
        }
    }
}

impl From<BadgeDelay> for u32 {
    fn from(value: BadgeDelay) -> Self {
        value.0
    }
}

impl JsonSchema for BadgeDelay {
    fn schema_name() -> Cow<'static, str> {
        "BadgeDelay".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "integer", "minimum": Self::MIN, "maximum": Self::MAX })
    }
}

/// How many times faster everything scrolls while `alt` is held: from 1 to
/// 20 (D862).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct ScrollFactor(u32);

impl ScrollFactor {
    /// The least value.
    pub const MIN: u32 = 1;
    /// The greatest value.
    pub const MAX: u32 = 20;

    /// The factor.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl Default for ScrollFactor {
    /// Five times, as in VS Code (D862).
    fn default() -> Self {
        Self(5)
    }
}

impl TryFrom<u32> for ScrollFactor {
    type Error = OutOfBounds;

    fn try_from(value: u32) -> Result<Self, OutOfBounds> {
        if (Self::MIN..=Self::MAX).contains(&value) {
            Ok(Self(value))
        } else {
            Err(OutOfBounds {
                min: Self::MIN,
                max: Self::MAX,
            })
        }
    }
}

impl From<ScrollFactor> for u32 {
    fn from(value: ScrollFactor) -> Self {
        value.0
    }
}

impl JsonSchema for ScrollFactor {
    fn schema_name() -> Cow<'static, str> {
        "ScrollFactor".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "integer", "minimum": Self::MIN, "maximum": Self::MAX })
    }
}

/// How far the wheel scrolls, in percent: from 10 to 1000 (D1310).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct WheelSpeed(u32);

impl WheelSpeed {
    /// The least value.
    pub const MIN: u32 = SPEED_MIN;
    /// The greatest value.
    pub const MAX: u32 = SPEED_MAX;

    /// The speed in percent.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl Default for WheelSpeed {
    /// A notch of three lines goes 100 pixels then, as in a browser.
    fn default() -> Self {
        Self(SPEED_DEFAULT)
    }
}

impl TryFrom<u32> for WheelSpeed {
    type Error = OutOfBounds;

    fn try_from(value: u32) -> Result<Self, OutOfBounds> {
        if (Self::MIN..=Self::MAX).contains(&value) {
            Ok(Self(value))
        } else {
            Err(OutOfBounds {
                min: Self::MIN,
                max: Self::MAX,
            })
        }
    }
}

impl From<WheelSpeed> for u32 {
    fn from(value: WheelSpeed) -> Self {
        value.0
    }
}

impl JsonSchema for WheelSpeed {
    fn schema_name() -> Cow<'static, str> {
        "WheelSpeed".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "integer", "minimum": Self::MIN, "maximum": Self::MAX })
    }
}

/// An account marker's short tag: up to three characters.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MarkerTag(pub String);

impl JsonSchema for MarkerTag {
    fn schema_name() -> Cow<'static, str> {
        "MarkerTag".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "maxLength": 3 })
    }
}

/// What an account does when its profile is connected (D595). Variants are
/// listed from the one that connects least to the one that connects most.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
#[schemars(transform = crate::schema::off_last)]
pub enum StartMode {
    /// Stay paused each time, until you connect the account yourself.
    Paused,
    /// Stay paused until you turn to the account: you move to one of its
    /// panels, open one, or choose the account in the navigator or a
    /// switcher.
    OnDemand,
    /// Connect together with the profile.
    #[default]
    Auto,
}

/// When each account connects.
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "accounts.connection")]
pub struct Accounts {
    /// # When the account connects
    /// What the account does when its profile is connected. While it is
    /// paused, Kyubi has no connection to its homeserver: nothing is fetched
    /// or sent for it, and it notifies you of nothing. An account you paused
    /// yourself stays paused until you connect it, whatever this says.
    #[setting(max_scope = "account", safe = "variants", tags = ["privacy", "network"], keywords = ["pause", "start", "connect", "online", "linking", "on demand"])]
    pub start_mode: StartMode,

    /// # Pause when unused after
    /// For an account that connects on demand: how many minutes after you
    /// last used one of its panels it pauses again, and up to a quarter of
    /// that longer, at random. It waits while something is still being sent.
    /// Messages that arrive while it is paused are neither fetched nor
    /// notified until you turn to it again. 0 never pauses it.
    #[setting(max_scope = "account", tags = ["privacy", "network"], keywords = ["pause", "idle", "unused", "minutes", "linking", "on demand"])]
    pub idle_pause_minutes: u32,
}

/// What an account is called, here and by others. Its marker on panels, tabs
/// and composers has its identity colour or none
/// (`appearance.identity_colours.account_marker`), never one from its place in
/// the list (D140), and never the colour alone: the tag or the account's label
/// is always shown too.
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "accounts.names")]
pub struct AccountNames {
    /// # Account tag
    /// A short tag of up to three characters shown beside the marker's
    /// colour. Empty shows the account's label instead.
    #[setting(max_scope = "account", identifies = true)]
    pub tag: MarkerTag,

    /// # Device name
    /// The display name of this account's device on this computer. Every
    /// user who can see the account's keys can read it, and so can its
    /// homeserver. Empty, the default, is no name: Kyubi sends none of its
    /// own. Not applied yet: Kyubi does not send this value, and so the
    /// settings editor leaves it out. "Rename" in the account manager names
    /// the device, and that name is not kept here.
    #[setting(max_scope = "account", identifies = true, unlisted, tags = ["privacy"], keywords = ["device", "session", "display name"])]
    pub device: String,
}

/// Which profile Kyubi connects when it starts: `last`, `ask`, or a
/// profile's name, which has the same form (D241).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StartProfile(pub String);

impl Default for StartProfile {
    fn default() -> Self {
        Self("last".to_owned())
    }
}

impl JsonSchema for StartProfile {
    fn schema_name() -> Cow<'static, str> {
        "StartProfile".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "pattern": "^[a-z0-9][a-z0-9_-]{0,31}$" })
    }
}

/// How Kyubi starts.
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "general.start")]
pub struct Application {
    /// # Profile to start with
    /// The profile whose accounts connect when Kyubi starts. `last` is the
    /// profile you used last. `ask` connects nothing and shows your
    /// profiles. Anything else is the name of a profile.
    /// `kyubi --profile` overrides this for one run.
    #[setting(max_scope = "application", tags = ["privacy"], keywords = ["profile", "start", "launch", "last", "ask"])]
    pub profile: StartProfile,
}

/// Which links other programs may open in Kyubi.
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "general.outside_links")]
pub struct SystemLinks {
    /// # Open Matrix links with Kyubi
    /// Have the system open `matrix:` links with Kyubi, those on web pages and
    /// in mails for example. Kyubi asks before it opens one, and as which
    /// account. Web addresses, matrix.to among them, still open in your
    /// browser. Where another program opens Matrix links, it keeps them. Every
    /// program of yours can see that this is on, and some browsers let web
    /// pages find out which kinds of links a computer opens.
    #[setting(max_scope = "application", safe = false, tags = ["privacy"], keywords = ["default", "scheme", "handler", "protocol", "browser", "uri", "url", "register", "operating system"])]
    pub matrix: bool,
    /// # Open links to Kyubi's settings from other programs
    /// Have the system open `kyubi:` links with Kyubi, which show one of its
    /// settings. Kyubi asks before it shows it, and the link changes
    /// nothing. In Kyubi's own messages they work without this. Every
    /// program of yours can see that this is on, and some browsers let web
    /// pages find out which kinds of links a computer opens, which would
    /// tell them that you use Kyubi.
    #[setting(max_scope = "application", safe = false, tags = ["privacy"], keywords = ["default", "scheme", "handler", "protocol", "browser", "uri", "url", "register", "operating system"])]
    pub kyubi: bool,
}

/// What a profile is called: up to 64 characters of any text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProfileLabel(pub String);

impl JsonSchema for ProfileLabel {
    fn schema_name() -> Cow<'static, str> {
        "ProfileLabel".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "maxLength": 64 })
    }
}

/// What the window's profile is called.
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "general.profile")]
pub struct Profile {
    /// # Profile label
    /// What the profile is called in the window. Empty shows the name of
    /// its settings folder. The label is kept in plain text, as every
    /// setting is.
    #[setting(max_scope = "profile", keywords = ["profile", "name", "rename", "title"])]
    pub label: ProfileLabel,
}

/// The order the navigator lists rooms in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RoomSort {
    /// The rooms with the latest activity first.
    #[default]
    Recent,
    /// By name.
    Name,
    /// As each space orders its rooms. Rooms outside spaces and direct
    /// messages keep the latest activity first.
    SpaceOrder,
}

/// What a row of the navigator shows of a room.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RoomRows {
    /// The room's picture and name, on one line.
    #[default]
    Compact,
    /// A larger picture, the name, and under it the room's latest message
    /// and who sent it, cut to fit.
    Preview,
}

/// Which rooms of the navigator show their latest message in a tooltip.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RoomTips {
    /// Every room, also while the list shows names alone.
    Always,
    /// The rooms that show the message in the list too, where it is cut to
    /// fit. While the list shows names alone, no tooltip shows a message.
    #[default]
    AsRows,
    /// None.
    Never,
}

/// Where the navigator's account rail stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AccountRail {
    /// Above the rooms and spaces.
    #[default]
    Top,
    /// Below them.
    Bottom,
}

/// Whether a space has a tab in the space rail (D940).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SpaceInRail {
    /// A tab unless the space is in another one.
    #[default]
    Automatic,
    /// A tab, also when the space is in another one.
    Shown,
    /// No tab. A space that is in no other one is then listed with the rooms
    /// outside spaces.
    Hidden,
}

/// The list of rooms and spaces.
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "interface.navigator")]
pub struct Navigator {
    /// # Room order
    /// The order rooms are listed in. Subspaces always come after the
    /// rooms beside them. The button at the top of the list changes it, for
    /// the space shown alone while a space is.
    #[setting(max_scope = "space", keywords = ["sort", "order", "alphabetic", "recent", "rooms"])]
    pub sort: RoomSort,
    /// # Room rows
    /// What each row of the list shows. The latest message and its
    /// sender's name are read from this computer; showing them asks no
    /// server for anything.
    #[setting(max_scope = "account", keywords = ["list", "preview", "message", "compact", "rooms"])]
    pub rows: RoomRows,
    /// # Latest message in tooltips
    /// Where the pointer rests on a room in the list, show more of its
    /// latest message than the list has room for. The message is read from
    /// this computer; no server is asked for anything.
    #[setting(max_scope = "account", keywords = ["hover", "tooltip", "preview", "message", "rooms", "privacy"])]
    pub tooltips: RoomTips,
    /// # Account rail
    /// Whether your accounts stand above the rooms and spaces or below
    /// them.
    #[setting(max_scope = "profile", keywords = ["accounts", "rail", "bottom", "top", "position"])]
    pub account_rail: AccountRail,
    /// # Dot on open accounts
    /// Mark the accounts in the account rail that have a room or another view
    /// open.
    #[setting(max_scope = "profile", keywords = ["account", "rail", "open", "tab", "panel", "dot", "indicator", "presence"])]
    pub open_account_dot: bool,
    /// # Keep the order of spaces on the homeserver
    /// When you move a space in the space rail, save the order in your
    /// account, where Element and other clients read it too. Your homeserver
    /// then learns that order and when you change it. Turning this on sends
    /// nothing yet: the next move does. Off, the order stays on this
    /// computer. Which spaces you pin or take off the rail always does.
    #[setting(max_scope = "account", tags = ["privacy", "homeserver"], keywords = ["space", "order", "sort", "account data", "element", "sync"])]
    pub share_space_order: bool,
    /// # Tab in the space rail
    /// Whether the space has a tab in the space rail. Pinning a space and
    /// taking it off the rail write it for that space; set anywhere else it
    /// does nothing.
    #[setting(max_scope = "space", unlisted, keywords = ["space", "pin", "rail"])]
    pub space_tab: SpaceInRail,
    /// # Place in the space rail
    /// Where a space you moved stands among the others: the rail sorts them
    /// by this text. Moving a space writes it for that space; set anywhere
    /// else it does nothing.
    #[setting(max_scope = "space", unlisted, identifies = false, keywords = ["space", "order", "rail"])]
    pub space_place: String,
    /// # Always show the open room
    /// The list goes to the room you are in: it shows a space that has it,
    /// selects it and scrolls to it. You can still look at other spaces, and
    /// the list comes back when you go back to the room. The button with
    /// the crosshair over the list changes this too.
    #[setting(max_scope = "profile", keywords = ["active", "current", "focus", "follow", "reveal", "scroll", "sync", "rooms"])]
    pub follow_open_room: bool,
}

/// What makes a preview a tab of its own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum KeepPreviews {
    /// Using it: writing in the room, sending from it, or changing
    /// something in a view. Looking at it does not.
    #[default]
    WhenUsed,
    /// Only asking for it: a double click, "Keep open", "Open in new tab", or
    /// moving it. Until then the next thing opened takes its place, and
    /// what was written waits in its room.
    WhenAsked,
}

/// What the tabs of a group do where they don't all fit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TabOverflow {
    /// They keep their width in one row, which the mouse wheel scrolls.
    #[default]
    Scroll,
    /// They get narrower together, down to a mark and a few letters. Then
    /// the row scrolls.
    Shrink,
    /// They go on in a second and a third row. Then the rows scroll.
    Wrap,
}

/// What you open shows in one place, as a preview: the next thing you open
/// takes that place, unless the preview has become a tab.
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "interface.tabs")]
pub struct Tabs {
    /// # When a preview becomes a tab
    /// Whether what you do in a preview makes it a tab, or only asking for
    /// a tab does.
    #[setting(max_scope = "profile", keywords = ["tab", "preview", "keep", "open", "composer"])]
    pub keep_previews: KeepPreviews,
    /// # When tabs don't fit
    /// What a group's tabs do when there are more than fit. The tab you are
    /// on always shows, and while some are out of view a button at the end
    /// says how many, with what is unread in them, and lists all tabs.
    #[setting(
        max_scope = "profile",
        keywords = ["tab", "overflow", "scroll", "shrink", "wrap", "rows", "width", "many"]
    )]
    pub overflow: TabOverflow,
    /// # Names on pinned tabs
    /// Whether a pinned tab shows its name beside its icon. Without it, the
    /// name shows while the pointer is over the tab.
    #[setting(max_scope = "profile", keywords = ["tab", "pin", "pinned", "icon", "name", "title"])]
    pub pinned_names: bool,
}

/// How the profile network map sizes room nodes (D1070).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum NetworkMapSizeMode {
    /// Outer square scales with membership count; inner core scales with
    /// messages per day.
    #[default]
    Dual,
    /// Room size reflects membership count alone.
    Members,
    /// Room size reflects messages per day alone.
    Activity,
}

/// Which activity window the profile network map starts on (D1070).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum NetworkMapWindow {
    /// Last 24 hours.
    #[serde(rename = "24h")]
    Hours24,
    /// Last 7 days.
    #[default]
    #[serde(rename = "7d")]
    Days7,
    /// Last 30 days.
    #[serde(rename = "30d")]
    Days30,
    /// All locally indexed history (up to 365-day span normalization).
    #[serde(rename = "all")]
    All,
}

/// Which labels the profile network map draws on its canvas (D1070).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum NetworkMapLabels {
    /// Spaces, own accounts, prominent rooms, and whatever is focused or
    /// hovered.
    #[default]
    Auto,
    /// Every node that fits without overlapping another label.
    All,
    /// Only the hovered or selected node and its neighbours.
    None,
}

/// How the profile network map shows direct chats (D1291).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum NetworkMapDirectChats {
    /// As a line between the people in them. A chat of more than four people
    /// is a room.
    #[default]
    Lines,
    /// As rooms.
    Rooms,
    /// Not at all.
    Hidden,
}

/// What the shape of a node of the profile network map says (D1294).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum NetworkMapNodeShape {
    /// What it is: a space is a hexagon, a room a square, a person a circle.
    #[default]
    Type,
    /// Nothing: every node is a circle.
    Circle,
}

/// What the colour of a node of the profile network map says (D1294).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum NetworkMapNodeColour {
    /// Which one it is: everybody and every room has a colour of their own, as
    /// everywhere in Kyubi.
    #[default]
    Own,
    /// What it is: one colour for people, one for rooms, one for spaces and one
    /// for your accounts.
    Type,
}

/// Defaults for the 2D profile network map (D1070). Everything it shows is
/// read from local synced state and asks no server for anything.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "interface.network_map")]
pub struct NetworkMap {
    /// # Room sizing
    /// Whether rooms show memberships and message activity together
    /// (`dual`), memberships alone (`members`), or activity alone
    /// (`activity`).
    #[setting(max_scope = "profile", keywords = ["network", "map", "graph", "size", "dual", "members", "activity"])]
    pub size_mode: NetworkMapSizeMode,
    /// # Activity window
    /// How far back local message counts are measured (`24h`, `7d`, `30d`,
    /// or `all`).
    #[setting(max_scope = "profile", keywords = ["network", "map", "graph", "window", "activity", "days"])]
    pub window: NetworkMapWindow,
    /// # Show space hierarchy
    /// Draw directed canonical and listed space arcs.
    #[setting(max_scope = "profile", keywords = ["network", "map", "graph", "spaces", "hierarchy"])]
    pub show_hierarchy: bool,
    /// # Show outlines of spaces
    /// Draw an outline around everything in a space. Two outlines overlap only
    /// around what is in both spaces.
    #[setting(max_scope = "profile", keywords = ["network", "map", "graph", "spaces", "hulls", "outlines", "venn"])]
    pub show_hulls: bool,
    /// # Show people
    /// Include locally observed active people beside rooms and spaces.
    #[setting(max_scope = "profile", keywords = ["network", "map", "graph", "people", "members"])]
    pub show_people: bool,
    /// # Direct chats
    /// Whether a direct chat is a line between the people in it (`lines`), a
    /// room like any other (`rooms`), or left out (`hidden`).
    #[setting(max_scope = "profile", keywords = ["network", "map", "graph", "direct", "dm", "chats", "lines"])]
    pub direct_chats: NetworkMapDirectChats,
    /// # Replies and mentions as lines
    /// Draw a line between two people where one answered the other or mentioned
    /// them within the activity window.
    #[setting(max_scope = "profile", keywords = ["network", "map", "graph", "replies", "mentions", "people", "lines"])]
    pub talk_lines: bool,
    /// # Labels
    /// Which node labels are shown on the canvas (`auto`, `all`, or `none`).
    #[setting(max_scope = "profile", keywords = ["network", "map", "graph", "labels"])]
    pub labels: NetworkMapLabels,
    /// # Shapes of nodes
    /// Whether each type of node has a shape of its own (`type`), or all are
    /// circles (`circle`).
    #[setting(max_scope = "profile", keywords = ["network", "map", "graph", "shape", "circle", "nodes"])]
    pub node_shape: NetworkMapNodeShape,
    /// # Colours of nodes
    /// Whether a node's colour says which one it is (`own`) or what it is
    /// (`type`).
    #[setting(max_scope = "profile", keywords = ["network", "map", "graph", "colour", "color", "nodes"])]
    pub node_colour: NetworkMapNodeColour,
    /// # Pictures
    /// Show the pictures of people, rooms and spaces in their nodes, where they
    /// are stored on this device already. No server is asked for one.
    #[setting(max_scope = "profile", keywords = ["network", "map", "graph", "avatar", "picture", "image"])]
    pub pictures: bool,
    /// # Count rooms in a space's size
    /// Whether a space is drawn larger for the members of the rooms in it too,
    /// and not for its own alone.
    #[setting(max_scope = "profile", keywords = ["network", "map", "graph", "space", "size", "members"])]
    pub count_space_rooms: bool,
    /// # Live message signals
    /// Animate incoming synced messages along edges while the map is open.
    /// Off whenever reduced motion is active.
    #[setting(max_scope = "profile", keywords = ["network", "map", "graph", "signals", "animation", "live"])]
    pub live_signals: bool,
    /// # People per room
    /// Most locally observed people shown for one room (0 to 5000).
    #[setting(max_scope = "profile", keywords = ["network", "map", "graph", "people", "cap", "limit"])]
    pub max_people_per_room: Within<0, 5000, 50>,
    /// # Total people
    /// Most locally observed people shown across the whole map (0 to 20000).
    #[setting(max_scope = "profile", keywords = ["network", "map", "graph", "people", "cap", "limit"])]
    pub max_people_total: Within<0, 20000, 1500>,
    /// # Lines at once
    /// Most lines between people and rooms drawn at the same time (0 to
    /// 200000). Of more, each person's busiest line comes first, then others
    /// with messages. More lines need more memory and a faster graphics card.
    #[setting(max_scope = "profile", keywords = ["network", "map", "graph", "lines", "edges", "speed", "memory", "limit"])]
    pub max_lines: Within<0, 200_000, 20_000>,
}

impl Default for NetworkMap {
    fn default() -> Self {
        Self {
            size_mode: NetworkMapSizeMode::default(),
            window: NetworkMapWindow::default(),
            show_hierarchy: true,
            show_hulls: true,
            show_people: true,
            direct_chats: NetworkMapDirectChats::default(),
            talk_lines: true,
            labels: NetworkMapLabels::default(),
            node_shape: NetworkMapNodeShape::default(),
            node_colour: NetworkMapNodeColour::default(),
            pictures: true,
            count_space_rooms: false,
            live_signals: true,
            max_people_per_room: Within::default(),
            max_people_total: Within::default(),
            max_lines: Within::default(),
        }
    }
}

/// # Tasks
///
/// What the list of background tasks shows (D1362). Each task is listed at
/// once, once it takes long, or not at all; none of these changes what it
/// does.
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "interface.tasks")]
pub struct TaskList {
    /// # List slow tasks after
    /// How many seconds a task takes before it is listed (0 to 3600), where
    /// it isn't listed from its start.
    #[setting(max_scope = "profile", keywords = ["tasks", "background", "slow", "time", "progress", "delay"])]
    pub list_after_seconds: Within<0, 3600, 5>,
    /// # List bulk commands from
    /// A command on this many people, rooms, settings or messages is listed
    /// from its start (1 to 10000), and stays after its end until you clear
    /// it. A smaller one is listed only if it takes long. One on several that
    /// is not done for all of them is always listed.
    #[setting(max_scope = "profile", keywords = ["tasks", "background", "bulk", "several", "rooms", "people"])]
    pub list_bulk_from: Within<1, 10000, 2>,
    /// # List marking as read from
    /// The same for marking rooms as read, counted in rooms (1 to 10000).
    #[setting(max_scope = "profile", keywords = ["tasks", "background", "bulk", "read", "unread", "rooms"])]
    pub list_marked_read_from: Within<1, 10000, 20>,
    /// # List files from
    /// How many megabytes a file has that is listed while it is sent, or
    /// fetched to be saved (0 to 100000). A smaller one is never listed,
    /// however long it takes.
    #[setting(max_scope = "profile", keywords = ["tasks", "background", "download", "upload", "save", "file", "size"])]
    pub list_files_from_mb: Within<0, 100_000, 0>,
    /// # Finished tasks to keep
    /// How many finished tasks stay on the list until you clear them (0 to
    /// 1000). Those that were not done for everything stay up to 50 at
    /// least, and those that were cut off always.
    #[setting(max_scope = "profile", keywords = ["tasks", "background", "finished", "ended", "done", "keep", "history"])]
    pub keep_ended: Within<0, 1000, 50>,
}

/// The key that sends a message.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SendKey {
    /// Enter sends, and so does Ctrl+Enter, or Cmd+Enter on macOS.
    #[default]
    Enter,
    /// Ctrl+Enter sends, or Cmd+Enter on macOS. Enter starts a new line.
    CtrlEnter,
}

/// When Kyubi asks before a message goes out, in a dialog that names the
/// account it is sent as.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ConfirmSend {
    /// Ask before every send.
    Always,
    /// Ask before the first send of the session.
    FirstInSession,
    /// Never ask.
    #[default]
    Never,
}

/// Which pastes ask first (D351). Variants are listed from the safest to the
/// least safe.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
pub enum PasteCheck {
    /// Text copied as any other account.
    OtherAccount,
    /// Text copied as an account of another profile.
    #[default]
    OtherProfile,
    /// None.
    Never,
}

/// The field that messages are written in.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "writing.composer")]
pub struct Composer {
    /// # Confirm before sending
    /// Ask before sending, naming the account the message goes out as. For
    /// accounts you want to be careful with.
    #[setting(keywords = ["confirm", "send", "account"])]
    pub confirm_send: ConfirmSend,
    /// Read what you write as Markdown: `**bold**`, `||spoiler||`, `-# small`
    /// and the rest is coloured as you type and sent as formatting. When off,
    /// messages go out exactly as typed.
    #[setting(keywords = ["markdown", "formatting", "spoiler", "bold", "highlight"])]
    pub markdown: bool,
    /// # Notify the person you reply to
    /// How the bell of a new reply stands: whether the reply mentions the
    /// person it answers, so that they are notified. You can turn the bell
    /// on each reply. Somebody you name in the text is notified all the
    /// same.
    #[setting(keywords = ["reply", "bell", "mention", "ping", "notification", "silent"])]
    pub notify_on_reply: bool,
    /// # Ask before pasting from another account
    /// Ask first when text copied as one of your accounts is pasted into a
    /// message of another. Only copies made in Kyubi are known.
    #[setting(safe = "variants", tags = ["privacy"], keywords = ["paste", "copy", "clipboard", "wrong account"])]
    pub paste_check: PasteCheck,
    /// # Read-only
    /// Read here and send nothing the others would see: no messages,
    /// reactions or votes, nor that you are writing, and read receipts stay
    /// private. Joining, leaving and verifying still work.
    #[setting(safe = true, tags = ["privacy"], keywords = ["read-only", "read only", "lurk", "watch", "wrong account"])]
    pub read_only: bool,
    /// # Key that sends a message
    /// The key that sends what you are writing in a room or a thread.
    /// Shift+Enter always starts a new line.
    #[setting(keywords = ["enter", "send", "new line", "ctrl"])]
    pub send_key: SendKey,
    /// # Silly commands
    /// Offer `/shrug`, `/tableflip`, `/unflip` and `/lenny`, which put a
    /// face made of characters behind your message.
    #[setting(max_scope = "account", keywords = ["fun", "face", "emoticon", "shrug", "lenny", "tableflip", "unflip", "kaomoji", "slash command"])]
    pub silly_commands: bool,
}

impl Default for Composer {
    /// Markdown is on (D180), and a reply notifies (D695).
    fn default() -> Self {
        Self {
            confirm_send: ConfirmSend::default(),
            markdown: true,
            notify_on_reply: true,
            paste_check: PasteCheck::default(),
            read_only: false,
            send_key: SendKey::default(),
            silly_commands: false,
        }
    }
}

/// Whether a long message goes as a file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SendAsFile {
    /// Send it as a file without asking. One that hides text, and one sent
    /// with `/me` or `/notice`, still asks, since a file cannot do that.
    Automatic,
    /// Ask each time.
    #[default]
    Ask,
    /// Send it as a message. One too long for Matrix still asks.
    Off,
}

/// The kind of file a long message is sent as.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum LongFileType {
    /// Markdown, `message.md`. A message that is not read as Markdown is
    /// plain text all the same.
    #[default]
    Markdown,
    /// Plain text, `message.txt`.
    Text,
}

/// When a long message is sent as a file instead.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "writing.long_messages")]
pub struct LongMessages {
    /// # Send long messages as a file
    /// What happens to a message that is longer than the limits below. The
    /// `/paste` command sends a file whatever this says.
    #[setting(keywords = ["long", "file", "paste", "markdown", "attachment", "automatic", "ask"])]
    pub send_as_file: SendAsFile,
    /// # Characters before a message is long
    /// A message with more characters than this is long. 0 for no limit.
    #[setting(keywords = ["long", "limit", "length", "size"])]
    pub characters: u32,
    /// # Lines before a message is long
    /// A message with more lines than this is long. 0 for no limit.
    #[setting(keywords = ["long", "limit", "length", "size"])]
    pub lines: u32,
    /// # File type
    /// The kind of file a long message is sent as.
    #[setting(keywords = ["markdown", "text", "md", "txt", "paste"])]
    pub file_type: LongFileType,
}

impl Default for LongMessages {
    /// Asking, past 4,000 characters or 100 lines (D670).
    fn default() -> Self {
        Self {
            send_as_file: SendAsFile::default(),
            characters: 4000,
            lines: 100,
            file_type: LongFileType::default(),
        }
    }
}

/// How far back old messages are fetched, so that a search finds them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum SearchHistory {
    /// Not chosen yet: nothing old is fetched, and the first search asks.
    #[default]
    #[serde(rename = "ask")]
    Ask,
    /// Everything there is.
    #[serde(rename = "everything")]
    Everything,
    /// The last five years.
    #[serde(rename = "5-years")]
    Years5,
    /// The last year.
    #[serde(rename = "1-year")]
    Year1,
    /// The last 90 days.
    #[serde(rename = "90-days")]
    Days90,
    /// Only what arrives from now on, with what a sync left out.
    #[serde(rename = "arriving")]
    Arriving,
    /// Keep nothing for the search, and delete what it has. Nothing of the
    /// room is found then.
    #[serde(rename = "off")]
    Off,
}

/// After how long the search lets go of a message.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum SearchDeleteAfter {
    /// After 30 days.
    #[serde(rename = "30-days")]
    Days30,
    /// After 90 days.
    #[serde(rename = "90-days")]
    Days90,
    /// After a year.
    #[serde(rename = "1-year")]
    Year1,
    /// After five years.
    #[serde(rename = "5-years")]
    Years5,
    /// Keep every message, as long as there is space.
    #[default]
    #[serde(rename = "never")]
    Never,
}

/// What old messages are kept for the search.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "messages.search")]
pub struct Search {
    /// # Fetch old messages
    /// How far back Kyubi fetches old messages from the homeserver, so that
    /// a search on this computer finds them. They are kept encrypted. The
    /// homeserver sees that they are fetched, slowly and room by room.
    #[setting(tags = ["privacy"], keywords = ["search", "history", "old messages", "index", "download", "crawl", "offline"])]
    pub history: SearchHistory,
    /// # Delete old messages
    /// After how long a message is deleted from what is kept for the search.
    /// A search finds it no more. It stays on the homeserver and in the room.
    /// A room is not fetched further back than this.
    #[setting(tags = ["privacy"], keywords = ["search", "delete", "expire", "retention", "old messages", "index", "age"])]
    pub delete_after: SearchDeleteAfter,
    /// # Space for the search
    /// How many megabytes the messages kept for the search may take, for all
    /// accounts of a profile together. When they take more, the oldest are
    /// deleted from the search, those of the largest account first, and no
    /// older ones are fetched. With 0 each account keeps one day.
    #[setting(max_scope = "profile", keywords = ["search", "disk", "space", "size", "storage", "index", "limit"])]
    pub max_disk: u32,
}

impl Default for Search {
    /// Nothing fetched before the user was asked, and 1 GB (D893).
    fn default() -> Self {
        Self {
            history: SearchHistory::default(),
            delete_after: SearchDeleteAfter::default(),
            max_disk: 1000,
        }
    }
}

/// Whether spelling is checked, and in which languages.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "writing.spelling")]
pub struct Spellcheck {
    /// # Check spelling
    /// Underline misspelled words while you write. Nothing you write leaves
    /// this computer for it, and your system's own checker is not used.
    #[setting(identifies = false, keywords = ["spelling", "spellcheck", "typo", "dictionary"])]
    pub enabled: bool,
    /// # Spelling languages
    /// Languages the composer checks spelling in, as language tags like
    /// `en-GB`. A word is right if one of them has it. Languages set at every
    /// scope are combined; with none, it is your system's language. Kyubi
    /// has `en-US`, `en-GB`, `en-AU`, `en-CA`, `de-DE`, `de-AT`, `de-CH`,
    /// `fr-FR`, `es-ES`, `pt-BR`, `pt-PT`, `it-IT`, `nl-NL`, `pl-PL`,
    /// `ru-RU` and `sv-SE`, and the Hunspell dictionaries that you put in
    /// the folder `dictionaries` beside your settings.
    #[setting(identifies = false, merge = "union", keywords = ["spelling", "dictionary"])]
    pub languages: BTreeSet<String>,
}

impl Default for Spellcheck {
    /// On, since it asks nobody (D1384), in the system's language.
    fn default() -> Self {
        Self {
            enabled: true,
            languages: BTreeSet::new(),
        }
    }
}

/// Whether sending one message to several rooms asks first when it goes
/// through more than one account. Variants are listed from the safest to the
/// least safe.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
pub enum BroadcastAccounts {
    /// Ask, naming each account.
    #[default]
    Ask,
    /// Send without asking.
    Allow,
}

/// Which rooms are ticked when the list of rooms to send to opens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum BroadcastPreselect {
    /// The room or thread you are writing in.
    #[default]
    Room,
    /// Every room and thread open in the same tab group.
    Group,
    /// The room or thread each tab group shows.
    Shown,
    /// Every room and thread open in the window.
    Open,
}

/// Sending one message to several rooms at once.
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "writing.several_rooms")]
pub struct Broadcast {
    /// # Ask before sending through several accounts
    /// Ask before one message goes out through more than one of your
    /// accounts, or through another account than the one you are writing
    /// with. Anyone who sees the same text from two accounts at once can
    /// tell that they belong to one person.
    #[setting(max_scope = "profile", safe = "variants", tags = ["privacy"], keywords = ["confirm", "several", "accounts", "broadcast"])]
    pub confirm_accounts: BroadcastAccounts,
    /// # Keep messages to several rooms out
    /// Nothing that is sent to several rooms at once goes here, through any
    /// account of this profile: no message, file or forward. For a space,
    /// this holds for every room it lists, and for those of the spaces it
    /// lists. A room can say otherwise for itself. Writing or forwarding to
    /// one room alone still works.
    #[setting(safe = true, tags = ["privacy"], keywords = ["several", "rooms", "broadcast", "forbid", "never", "exclude", "forward"])]
    pub keep_out: bool,
    /// # Rooms ticked at first
    /// Which rooms are ticked when you choose the rooms to send to.
    #[setting(max_scope = "profile", keywords = ["several", "rooms", "select", "broadcast"])]
    pub preselect: BroadcastPreselect,
}

/// How changes of one type are shown in the timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum EventVisibility {
    /// A line of its own.
    Shown,
    /// One line together with the changes around it.
    Collapsed,
    /// Not shown.
    Hidden,
}

/// Which deleted messages leave a line in the timeline.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DeletedMessages {
    /// Every deleted message, several in a row as one line.
    All,
    /// Only your own messages that somebody else deleted.
    #[default]
    Own,
    /// No deleted message.
    None,
}

/// How the timeline shows an event that no feature module draws: the
/// generic fallback
/// ([features-and-mscs.md](../../../docs/features-and-mscs.md#the-generic-fallback-and-view-source)).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum UnsupportedEvents {
    /// Its text, when it has some, with an "unsupported" tag.
    #[default]
    Show,
    /// A one-line note naming the event's type.
    Stub,
    /// Nothing.
    Hide,
}

/// When animated images, stickers and custom emoji play. In the
/// full-screen viewer they always do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AnimatedImages {
    /// As long as they are on screen.
    Always,
    /// While the pointer is on them, or their message is selected.
    #[default]
    Hover,
    /// Only once you press play.
    Never,
}

/// What the timeline shows beside messages.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "messages.timeline")]
pub struct Timeline {
    /// # Show joins, leaves and name changes
    /// Show when people join, leave, are invited, kicked or banned, and when
    /// they change their name or picture. Turned off, none of it is shown,
    /// whatever is set for the type below.
    #[setting(keywords = ["membership", "member", "invite", "kick", "ban", "nickname", "avatar"])]
    pub show_membership_events: bool,

    /// # Changes of the room, by type
    /// How changes of a room are shown, by the type of state event that
    /// makes them: each on a line of its own, several in a row collapsed
    /// into one line, or not at all. Roles and permissions have a line of
    /// their own; any other type that is not set is collapsed.
    /// Messages are not changed by this. Entries set at different scopes are merged;
    /// a type you do not list keeps its value from a broader scope.
    #[setting(merge = "deep-merge", keywords = ["state", "event", "fold", "collapse", "hide", "topic", "roles", "power level", "permissions", "pinned"])]
    pub event_visibility: BTreeMap<String, EventVisibility>,

    /// # Deleted messages
    /// Which deleted messages leave a line where they stood, which says who
    /// deleted them and the reason, if there is one. What they said is
    /// gone. A message that began a thread always leaves one, so that you
    /// can still open the thread.
    #[setting(keywords = ["delete", "redact", "remove", "moderation", "moderator", "reason"])]
    pub show_deleted_messages: DeletedMessages,

    /// # Events Kyubi cannot show
    /// How an event Kyubi cannot show is drawn: its text with an
    /// "unsupported" tag, a one-line note, or nothing. Changes of the room
    /// are not among them, and an edit of an unknown event is never shown.
    #[setting(keywords = ["unknown", "custom", "fallback"])]
    pub unsupported_events: UnsupportedEvents,
}

/// How many of the most used reactions are offered: from none to six.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct MostUsed(u8);

impl MostUsed {
    /// The least value: nothing is offered or counted.
    pub const MIN: u8 = 0;
    /// The greatest value.
    pub const MAX: u8 = 6;

    /// How many.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl Default for MostUsed {
    /// Three (D515).
    fn default() -> Self {
        Self(3)
    }
}

impl TryFrom<u32> for MostUsed {
    type Error = OutOfBounds;

    fn try_from(value: u32) -> Result<Self, OutOfBounds> {
        u8::try_from(value)
            .ok()
            .filter(|most| (Self::MIN..=Self::MAX).contains(most))
            .map(Self)
            .ok_or(OutOfBounds {
                min: u32::from(Self::MIN),
                max: u32::from(Self::MAX),
            })
    }
}

impl From<MostUsed> for u32 {
    fn from(value: MostUsed) -> Self {
        Self::from(value.0)
    }
}

impl JsonSchema for MostUsed {
    fn schema_name() -> Cow<'static, str> {
        "MostUsed".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "integer", "minimum": Self::MIN, "maximum": Self::MAX })
    }
}

impl Default for Timeline {
    fn default() -> Self {
        Self {
            show_membership_events: true,
            event_visibility: BTreeMap::from([(
                "m.room.power_levels".to_owned(),
                EventVisibility::Shown,
            )]),
            show_deleted_messages: DeletedMessages::Own,
            unsupported_events: UnsupportedEvents::Show,
        }
    }
}

/// Pictures, videos and sound in messages.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "messages.media")]
pub struct MessageMedia {
    /// # Play animated images
    /// When animated images, stickers and custom emoji play. One that
    /// stands still has a badge, which plays it. In the full-screen viewer
    /// they always play. Playing one loads the whole file, so your
    /// homeserver learns when you looked at it. If your system asks for
    /// less motion, nothing plays until you press play.
    #[setting(keywords = ["gif", "webp", "apng", "animation", "motion", "stickers", "autoplay"])]
    pub animated_images: AnimatedImages,

    /// # Size of pictures in messages
    /// How wide and how high a picture in a message gets at most, from 80 to
    /// 640. Above 320, pictures can look soft on a display with a high
    /// resolution. A click shows a picture whole.
    #[setting(max_scope = "profile", keywords = ["image", "picture", "photo", "preview", "size", "large", "small", "width", "height"])]
    pub picture_size: Within<80, 640, 320>,
}

impl Default for MessageMedia {
    fn default() -> Self {
        Self {
            animated_images: AnimatedImages::Hover,
            picture_size: Within::default(),
        }
    }
}

/// The reactions offered for a message.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "messages.reactions")]
pub struct Reactions {
    /// # Quick reactions
    /// The reactions offered in a message's menu and under an image, in
    /// order; keys send the first three too. Each is an emoji or its name,
    /// such as `:tada:`. A custom emoji goes by its name, and is offered in
    /// the rooms that have it. The first eight count.
    // A custom emoji may be named after a person or a room.
    #[setting(identifies = true, keywords = ["emoji", "react", "default", "favourite"])]
    pub quick: Vec<String>,

    /// # Most used reactions
    /// How many of the reactions you send most are offered behind the quick
    /// ones, up to six. Kyubi counts what you send from this computer, for
    /// each account apart, and keeps the counts encrypted on it. With 0
    /// nothing is counted, and an account set to 0 has its counts deleted.
    #[setting(tags = ["privacy"], keywords = ["emoji", "react", "frequent", "recent"])]
    pub most_used: MostUsed,
}

impl Default for Reactions {
    fn default() -> Self {
        Self {
            quick: ["\u{1f44d}", "\u{2764}\u{fe0f}", "\u{1f44e}"]
                .map(str::to_owned)
                .to_vec(),
            most_used: MostUsed::default(),
        }
    }
}

/// What a link in a message opens with (D900): `ask`, `last`, `system`, or
/// a browser as [`LinkBrowser::browser`] names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OpenLinksWith(pub String);

impl OpenLinksWith {
    /// Ask at every link.
    pub const ASK: &str = "ask";
    /// The browser used last.
    pub const LAST: &str = "last";
    /// The system's browser.
    pub const SYSTEM: &str = "system";
}

impl Default for OpenLinksWith {
    fn default() -> Self {
        Self(Self::ASK.to_owned())
    }
}

impl JsonSchema for OpenLinksWith {
    fn schema_name() -> Cow<'static, str> {
        "OpenLinksWith".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "minLength": 1 })
    }
}

/// What a link may leave behind without a question (D902). Variants are
/// listed from the safest to the least safe.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
pub enum LeaveUnasked {
    /// Nothing: Kyubi asks before a link of an account over Tor or a proxy
    /// opens in a browser that does not use it.
    #[default]
    Never,
    /// The account's proxy.
    Proxy,
    /// Tor, and a proxy as well.
    Tor,
}

/// Whether a link may name a homeserver of the user's own (D1320). Variants
/// are listed from the safest to the least safe.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
pub enum OwnServerInLinks {
    /// Never. Where nobody else's server is in the room, the link names none
    /// and opens only for those who are in the room already.
    Never,
    /// Only where the room's own address is on it, or where no other server is
    /// in the room and you agree.
    #[default]
    Ask,
    /// Like any other server.
    Allow,
}

/// One browser of `general.links.browsers`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(inline)]
pub struct LinkBrowser {
    /// The browser: the name Kyubi gives one it found, or the full path of
    /// a program.
    pub browser: String,
    /// Whether it is offered for a link.
    #[serde(default = "shown")]
    pub show: bool,
    /// Whether it opens links in a private window, where it has them.
    #[serde(default)]
    pub private: bool,
}

/// A browser is offered unless its entry says otherwise.
fn shown() -> bool {
    true
}

/// What a link you copy or write says of you.
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "privacy.links")]
pub struct SharedLinks {
    /// # Your homeserver in links
    /// A link to a message names servers that others can join the room
    /// through, and a homeserver of yours among them can tell who you are.
    /// Kyubi takes the servers of the room's address and of its other
    /// members. Choose what it does with yours.
    #[setting(safe = "variants", tags = ["privacy"], keywords = ["permalink", "copy", "via", "matrix.to", "homeserver", "server", "leak", "share"])]
    pub own_server: OwnServerInLinks,
}

/// Which browser opens a link in a message.
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "general.links")]
pub struct Links {
    /// # Open links with
    /// Which browser a link in a message opens in: `ask` shows yours beside
    /// the link, `last` is the one you used last, `system` the one your
    /// system opens links with, and anything else names one. A link whose
    /// text names another site than it goes to always asks.
    #[setting(restricted, identifies = true, tags = ["privacy"], keywords = ["browser", "link", "url", "tor browser", "mullvad", "firefox", "chrome", "ask"], order = 10)]
    pub open_with: OpenLinksWith,
    /// # Leave Tor or a proxy without asking
    /// Only Tor Browser keeps a link on Tor, and no browser uses the
    /// account's proxy: any other shows the site your real address. Kyubi
    /// asks before that happens, unless you allow it here.
    #[setting(restricted, safe = "variants", tags = ["privacy"], keywords = ["browser", "link", "tor", "proxy", "address", "ask", "warning"], order = 20)]
    pub leave_unasked: LeaveUnasked,
    /// # Browsers
    /// The browsers offered for a link, in this order. Browsers Kyubi finds
    /// and you have not listed come after them.
    #[setting(max_scope = "profile", restricted, tags = ["privacy"], keywords = ["browser", "link", "order", "hide", "private window", "incognito", "tor browser", "mullvad"], order = 30)]
    pub browsers: Vec<LinkBrowser>,
}

/// What the account manager draws of the relays in an account's Tor circuit
/// before you press anything. Variants are listed from the one that draws
/// least.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
#[schemars(transform = crate::schema::off_last)]
pub enum TorCircuit {
    /// Only which relay is which.
    Hidden,
    /// The country of each relay as well.
    #[default]
    Countries,
    /// The country, the IP address and the network of each relay.
    Addresses,
}

/// Where Kyubi keeps the keys of what it stores on this computer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum KeyStorage {
    /// In the system's keyring, which opens when you log in. Where there is
    /// none, a passphrase.
    #[default]
    Keyring,
    /// Behind a passphrase, which Kyubi asks for each time it starts.
    Passphrase,
}

/// How Kyubi keeps what it stores here from others who use or find this
/// computer.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "security.lock")]
pub struct AtRest {
    /// # Keys of a new installation
    /// Where Kyubi keeps its keys when it starts without any accounts: in
    /// the system's keyring, or behind a passphrase. Where there are
    /// accounts already, this changes nothing; "Protect Kyubi with a
    /// passphrase" and "Stop asking for the passphrase" move their keys.
    #[setting(max_scope = "application", tags = ["privacy"], keywords = ["password", "passphrase", "keyring", "keychain", "encryption"])]
    pub key_storage: KeyStorage,
    /// # Lock after
    /// Lock Kyubi after this many minutes without a key, a click or a
    /// pointer movement in one of its windows. 0 is never. A locked Kyubi
    /// receives no messages. Locking needs a passphrase.
    #[setting(max_scope = "application", tags = ["privacy"], keywords = ["lock", "idle", "timeout", "passphrase"])]
    pub auto_lock_minutes: u32,
    /// # Lock with the screen
    /// Lock Kyubi when the system locks its screen. A locked Kyubi receives
    /// no messages. Locking needs a passphrase.
    #[setting(max_scope = "application", tags = ["privacy"], keywords = ["lock", "screen", "passphrase"])]
    pub lock_on_screen_lock: bool,
    /// # Lock before sleep
    /// Lock Kyubi when the computer goes to sleep, so that no key stays in
    /// its memory meanwhile. Locking needs a passphrase.
    #[setting(max_scope = "application", tags = ["privacy"], keywords = ["lock", "sleep", "suspend", "hibernate", "passphrase"])]
    pub lock_on_sleep: bool,
}

impl Default for AtRest {
    fn default() -> Self {
        Self {
            key_storage: KeyStorage::Keyring,
            auto_lock_minutes: 0,
            lock_on_screen_lock: false,
            lock_on_sleep: true,
        }
    }
}

/// When media and avatars load without a click. Variants are listed from the
/// safest to the least safe.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
#[schemars(transform = crate::schema::off_last)]
pub enum MediaAutoload {
    /// Never load media until you click it.
    Never,
    /// Load media in rooms you have joined. Invites, room previews and the
    /// room directory wait until you join or click.
    #[default]
    Joined,
    /// Load media everywhere, including invites and previews.
    All,
}

/// Whether kyubi looks for metadata in the files you sent. Variants are
/// listed from the safest, the one that asks the homeserver for nothing.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
#[schemars(transform = crate::schema::off_last)]
pub enum CheckOwnMedia {
    /// Never look.
    Never,
    /// Look at files that are on this computer anyway.
    #[default]
    Downloaded,
    /// Also download pictures you sent to look at them.
    Fetch,
}

/// Which media loads by itself, and what is said about its metadata.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "privacy.media")]
pub struct Media {
    /// # Load media automatically
    /// When images, other media and avatars load without a click. They load
    /// from your homeserver, which then knows that you saw them.
    #[setting(safe = "variants", sync = "default", tags = ["privacy", "network"], keywords = ["images", "avatars", "pictures"])]
    pub autoload: MediaAutoload,

    /// # Load media from other servers
    /// Also load media that other servers host without a click. Your
    /// homeserver fetches it for you, so the other server sees your
    /// homeserver and never this computer.
    #[setting(safe = false, sync = "default", tags = ["privacy", "network"], keywords = ["images", "avatars", "remote"])]
    pub autoload_other_servers: bool,

    /// # Check your own media for metadata
    /// Look for a location, a serial number, the camera and the like in the
    /// files you sent, from other apps too, and warn you under the message.
    /// `downloaded` looks at what is on this computer anyway, such as what
    /// you sent from here, and asks your homeserver for nothing. The timeline
    /// mostly has a small copy of the others, which holds none of this.
    /// `fetch` downloads each of those of up to 8 MiB once, after a random
    /// wait of up to five minutes. Your homeserver then sees a whole file
    /// fetched that was drawn as a small copy, a pattern that can help it
    /// recognise kyubi.
    #[setting(safe = "variants", sync = "default", tags = ["privacy", "network"], keywords = ["exif", "metadata", "location", "gps", "photos"])]
    pub check_own: CheckOwnMedia,

    /// # Mark messages whose media gives something away
    /// In rooms where you may delete other people's messages, note which
    /// messages hold a file with a location, a time, a name, a serial number
    /// or other hidden data. The note says what kind of thing it is and
    /// never what it says, and only you see it. It covers only files that
    /// are on this computer whole.
    #[setting(safe = false, sync = "default", tags = ["privacy"], keywords = ["exif", "metadata", "moderator", "location"])]
    pub mark_exposed: bool,

    /// # Share downloads between accounts
    /// Where several of the profile's accounts get the same encrypted picture
    /// or file, download it once and let the others use that copy. It saves data and
    /// time. The homeserver of an account that never downloads what it was
    /// sent can tell that you have it from another account, and somebody who
    /// sends a file to two accounts can find out that both are yours.
    #[setting(safe = false, max_scope = "profile", sync = "default", tags = ["privacy", "network"], keywords = ["cache", "pictures", "files", "duplicate", "twice", "data", "bandwidth"])]
    pub share_downloads: bool,
}

impl Default for Media {
    fn default() -> Self {
        Self {
            autoload: MediaAutoload::default(),
            autoload_other_servers: true,
            check_own: CheckOwnMedia::default(),
            mark_exposed: false,
            share_downloads: false,
        }
    }
}

/// How large a received file may be to be shown in Kyubi. Every limit has a
/// ceiling. Larger files can still be saved.
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "messages.media_limits")]
pub struct MediaLimits {
    /// # Pictures that load by themselves (MB)
    /// A larger picture waits for a click where its message has no small
    /// copy of it. A higher number costs data, and lets whoever writes in
    /// the room have your computer fetch more.
    #[setting(tags = ["network"], keywords = ["image", "picture", "size", "limit", "preview", "megabytes", "data"])]
    pub auto_mb: Within<1, { limits::MOST_PICTURE_MB }, { limits::AUTO_MB }>,

    /// # Largest picture (MB)
    /// A larger picture is not shown, not even after a click. A picture
    /// takes as much memory as its file has while it loads, and an animated
    /// one for as long as it plays.
    #[setting(tags = ["network"], keywords = ["image", "picture", "gif", "animation", "size", "limit", "click", "viewer", "megabytes"])]
    pub largest_mb: Within<1, { limits::MOST_PICTURE_MB }, { limits::LARGEST_MB }>,

    /// # Largest SVG drawing (MB)
    /// A larger drawing is shown as a file.
    #[setting(keywords = ["svg", "svgz", "vector", "drawing", "diagram", "size", "limit", "megabytes"])]
    pub svg_mb: Within<1, { limits::MOST_SVG_MB }, { limits::SVG_MB }>,

    /// # Time to draw an SVG (seconds)
    /// A drawing that takes longer is given up. One can be made to take for
    /// ever, and keeps a processor core busy and other pictures waiting
    /// until then.
    #[setting(keywords = ["svg", "svgz", "vector", "drawing", "diagram", "time limit", "timeout"])]
    pub svg_seconds: Within<1, { limits::MOST_SVG_SECONDS }, { limits::SVG_SECONDS }>,

    /// # Text files that load by themselves (KB)
    /// The first lines of a smaller text file show under its message. A
    /// larger one waits for a click.
    #[setting(tags = ["network"], keywords = ["text", "code", "file", "size", "limit", "preview", "kilobytes"])]
    pub text_preview_kb: Within<1, { limits::MOST_TEXT_PREVIEW_KB }, { limits::TEXT_PREVIEW_KB }>,

    /// # Largest text file (MB)
    /// A larger one does not open in Kyubi. A very long text makes the
    /// viewer slow to open.
    #[setting(tags = ["network"], keywords = ["text", "code", "file", "size", "limit", "viewer", "megabytes"])]
    pub text_mb: Within<1, { limits::MOST_TEXT_MB }, { limits::TEXT_MB }>,
}

/// Every picture you receive is decoded by a process of its own, which can
/// reach nothing else on this computer and ends with the picture.
#[derive(Setting, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[setting(group = "advanced.decoding")]
pub struct Decoding {
    /// # Pictures decoded at once
    /// More is faster where many pictures load together and the computer has
    /// the processor cores. Each can take up to 768 MB of memory while it
    /// works, though most take far less.
    #[setting(max_scope = "application", keywords = ["image", "picture", "process", "parallel", "speed", "cpu", "memory", "ram"])]
    pub at_once: Within<1, 16, MOST_IN_HAND>,

    /// # Processes that wait ready
    /// A picture shows a few milliseconds sooner where a process waits for
    /// it. One that waits takes about 1 MB of memory and none of the
    /// processor. With 0, each starts when its picture comes.
    #[setting(max_scope = "application", keywords = ["image", "picture", "process", "ready", "start", "speed", "memory", "ram"])]
    pub ready: Within<0, 16, MOST_IN_HAND>,

    /// # How long they wait (minutes)
    /// They end this long after the last picture, and start again with the
    /// next. 0 is for as long as Kyubi runs.
    #[setting(max_scope = "application", keywords = ["image", "picture", "process", "ready", "idle", "time", "memory", "ram"])]
    pub ready_minutes: Within<0, 1440, 0>,
}

/// Who learns how far you have read. Variants are listed from the safest to
/// the least safe.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
pub enum SendReceipts {
    /// Nobody. Kyubi keeps it on this computer alone. Other apps of your
    /// account, and the notifications on your phone, keep showing the
    /// messages as unread.
    None,
    /// Your homeserver, which tells the other apps of your account.
    #[default]
    Private,
    /// Everyone in the room, and your homeserver.
    Public,
}

/// Where your homeserver may be asked for what a link names. Variants are
/// listed from the safest, the one that asks for nothing.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
pub enum LinkLookUp {
    /// Never ask. A link shows what is on this computer.
    Never,
    /// Ask for links in messages that are not encrypted, which your
    /// homeserver can read anyway.
    #[default]
    Unencrypted,
    /// Ask for links in encrypted messages too. Your homeserver then learns
    /// that one of them links to what is asked for.
    Always,
}

/// When your other accounts ask their homeservers about a person. Variants
/// are listed from the safest to the least safe.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
#[schemars(transform = crate::schema::off_last)]
pub enum OthersAskAboutPeople {
    /// Never. The panel shows what this computer knows of their rooms.
    Never,
    /// Only when you choose "Refresh" in the panel.
    #[default]
    OnRefresh,
    /// Whenever you open the panel of somebody the account has met.
    Always,
}

/// When the profile's other accounts ask about a person (D1204).
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "privacy.people")]
pub struct People {
    /// # Ask with your other accounts too
    /// The panel of a person lists the rooms that each of your accounts
    /// shares with them. This computer knows nearly all of them. Your other
    /// accounts can also ask their homeservers, which gives the rest, and
    /// the names of the person's devices. But a homeserver that sees two
    /// accounts look at the same person within seconds can tell that both
    /// are yours.
    #[setting(max_scope = "profile", safe = "variants", tags = ["privacy", "network"], keywords = ["person", "panel", "profile", "shared rooms", "devices", "accounts", "linking"])]
    pub other_accounts: OthersAskAboutPeople,
}

/// What the tooltip of a link asks a server for.
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "privacy.tooltips")]
pub struct Tooltips {
    /// # Load what a link names
    /// While the pointer rests on a link to a message, Kyubi shows the
    /// message, and on a link to a person their name and picture. What is on
    /// this computer is always shown. For what is not, Kyubi can ask your
    /// homeserver, which then knows that you looked. Without that, a click
    /// still opens the link.
    #[setting(safe = "variants", sync = "default", tags = ["privacy", "network"], keywords = ["links", "tooltip", "hover", "preview", "permalink", "matrix.to"])]
    pub look_up: LinkLookUp,
}

/// What others see of what you do in a room.
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "privacy.activity")]
pub struct Activity {
    /// # Send read receipts
    /// Who learns how far you have read. With `none`, nothing is sent and
    /// rooms still become read in Kyubi on this computer. `private` tells
    /// your homeserver, so that your other apps show the messages as read,
    /// and `public` tells everyone in the room too.
    #[setting(safe = "variants", sync = "default", tags = ["privacy"], keywords = ["read", "seen", "unread", "public"])]
    pub read_receipts: SendReceipts,

    /// # Send typing notices
    /// Tell the room while you type a message. Off, Kyubi sends no typing
    /// notices. On, they still go only from the account of the panel you
    /// type in.
    #[setting(safe = false, sync = "default", tags = ["privacy"], keywords = ["typing", "writing"])]
    pub typing_notices: bool,
}

/// What happens to an attachment whose metadata Kyubi cannot remove. Variants
/// are listed from the safest to the least safe.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
pub enum Unstrippable {
    /// Refuse to send it.
    Refuse,
    /// Ask before sending it as it is.
    #[default]
    Ask,
}

/// What a file is called when it is sent (D583). Variants are listed from the
/// safest to the least safe.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
pub enum FilenameMode {
    /// By its type, such as `image.jpg`. Files of one type all have the same
    /// name.
    #[default]
    Neutral,
    /// A random name for each send, such as `3f9c07d2a41be856.jpg`.
    Random,
    /// The start of the SHA-256 hash of the file as it is sent. Whoever sees
    /// two copies can tell that they are the same file, in two rooms or from
    /// two accounts. A random name does not show that.
    Hash,
    /// The name it has on your computer.
    Original,
}

/// When the pre-send review panel appears for an attachment. Variants are
/// listed from the safest: a scope someone else shapes may ask for more
/// reviews, never fewer (D145).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
pub enum AttachmentReview {
    /// For every attachment.
    #[default]
    Always,
    /// Only for an attachment in which Kyubi found something it could not
    /// remove.
    WhenUnclean,
}

/// A whole number outside the bounds its setting takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutOfBounds {
    /// The least value the setting takes.
    pub min: u32,
    /// The greatest value the setting takes.
    pub max: u32,
}

impl std::fmt::Display for OutOfBounds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "a whole number from {} to {}", self.min, self.max)
    }
}

/// The long edge, in pixels, that a re-encoded image is scaled down to:
/// from 1 to 16384.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct MaxDimension(u32);

impl MaxDimension {
    /// The least value.
    pub const MIN: u32 = 1;
    /// The greatest value.
    pub const MAX: u32 = 16_384;

    /// The edge in pixels.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl Default for MaxDimension {
    /// 2048 pixels (D85).
    fn default() -> Self {
        Self(2048)
    }
}

impl TryFrom<u32> for MaxDimension {
    type Error = OutOfBounds;

    fn try_from(value: u32) -> Result<Self, OutOfBounds> {
        if (Self::MIN..=Self::MAX).contains(&value) {
            Ok(Self(value))
        } else {
            Err(OutOfBounds {
                min: Self::MIN,
                max: Self::MAX,
            })
        }
    }
}

impl From<MaxDimension> for u32 {
    fn from(value: MaxDimension) -> Self {
        value.0
    }
}

impl JsonSchema for MaxDimension {
    fn schema_name() -> Cow<'static, str> {
        "MaxDimension".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "integer", "minimum": Self::MIN, "maximum": Self::MAX })
    }
}

/// The quality a re-encoded image is written at as JPEG: from 1 to 100.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct JpegQuality(u8);

impl JpegQuality {
    /// The least value.
    pub const MIN: u8 = 1;
    /// The greatest value.
    pub const MAX: u8 = 100;

    /// The quality.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl Default for JpegQuality {
    /// 85 (D85).
    fn default() -> Self {
        Self(85)
    }
}

impl TryFrom<u32> for JpegQuality {
    type Error = OutOfBounds;

    fn try_from(value: u32) -> Result<Self, OutOfBounds> {
        u8::try_from(value)
            .ok()
            .filter(|q| (Self::MIN..=Self::MAX).contains(q))
            .map(Self)
            .ok_or(OutOfBounds {
                min: u32::from(Self::MIN),
                max: u32::from(Self::MAX),
            })
    }
}

impl From<JpegQuality> for u32 {
    fn from(value: JpegQuality) -> Self {
        Self::from(value.0)
    }
}

impl JsonSchema for JpegQuality {
    fn schema_name() -> Cow<'static, str> {
        "JpegQuality".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "integer", "minimum": Self::MIN, "maximum": Self::MAX })
    }
}

/// What is taken out of a file before it is sent.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "privacy.attachments")]
pub struct Attachments {
    /// # Remove metadata
    /// Remove what a file says about where, when and on what it was made
    /// before it is sent: images are re-encoded upright in sRGB, and the
    /// tags of audio files are removed. Off, files are sent as they are,
    /// after the review lists what they hold.
    #[setting(safe = true, tags = ["privacy"], keywords = ["metadata", "exif", "location", "gps", "strip"])]
    pub strip: bool,

    /// # Keep original quality
    /// Keep an image's own encoding, and remove its metadata part by part
    /// instead of encoding it again. The review panel's toggle changes it
    /// for one file.
    #[setting(safe = false, tags = ["privacy"], keywords = ["quality", "resolution", "re-encode"])]
    pub original_quality: bool,

    /// # File names
    /// What a file you send is called. Its own name often holds the time,
    /// the language or the app that made it. The review's choice changes it
    /// for one file.
    #[setting(safe = "variants", tags = ["privacy"], keywords = ["file name", "filename", "name", "hash", "random"])]
    pub filename_mode: FilenameMode,

    /// # When metadata cannot be removed
    /// What happens to a file whose metadata Kyubi cannot remove. A narrower
    /// scope can make this stricter, never looser.
    #[setting(merge = "tighten-only", safe = "variants", tags = ["privacy"], keywords = ["metadata", "exif"])]
    pub unstrippable: Unstrippable,

    /// # Show the review
    /// When the review panel appears before a file is sent. Not applied
    /// yet: the panel appears for every file, whatever this says, and so
    /// the settings editor leaves it out.
    #[setting(max_scope = "room", safe = "variants", unlisted, tags = ["privacy"], keywords = ["review", "confirm", "preview"])]
    pub review: AttachmentReview,

    /// # Forward encrypted files without copying
    /// Off, an encrypted file you forward is downloaded, checked for metadata
    /// and uploaded again with a new key, so nothing ties the two copies
    /// together. On, forwarding it into an encrypted room of the same account
    /// sends the same file and key, at once. Whoever is in both rooms can then
    /// tell that it is the same file, everyone there can tell which server it
    /// came from, and the servers can see both rooms fetch it. Kyubi does not
    /// look at its metadata, and it is gone from both rooms if it is deleted
    /// from that server. Both rooms need this on. Another account, and a room
    /// that is not encrypted, always get a new copy.
    #[setting(max_scope = "room", safe = false, tags = ["privacy"], keywords = ["forward", "copy", "reuse", "upload", "download", "key"])]
    pub forward_without_copying: bool,
}

impl Default for Attachments {
    /// Metadata removed, images re-encoded, neutral names, `ask` for what
    /// cannot be removed, the review for every file, a new copy of each
    /// forwarded one (D1372), a long edge of 2048 pixels at JPEG quality 85
    /// (D85)
    /// ([privacy-and-security.md, Defaults](../../../docs/privacy-and-security.md#defaults)).
    fn default() -> Self {
        Self {
            strip: true,
            original_quality: false,
            filename_mode: FilenameMode::Neutral,
            unstrippable: Unstrippable::Ask,
            review: AttachmentReview::Always,
            forward_without_copying: false,
        }
    }
}

/// How images you send are made smaller.
#[derive(Setting, Debug, Clone, PartialEq, Eq, Default)]
#[setting(group = "writing.images")]
pub struct SentImages {
    /// # Largest image size
    /// The longest edge, in pixels, of an image Kyubi encodes again to
    /// remove its metadata; a larger image is scaled down to it. Original
    /// quality keeps the image's size.
    #[setting(max_scope = "room", tags = ["privacy"], keywords = ["resolution", "size", "pixels", "downscale"])]
    pub max_dimension: MaxDimension,

    /// # JPEG quality
    /// The quality, from 1 to 100, at which Kyubi writes an image it encodes
    /// again as JPEG.
    #[setting(max_scope = "room", tags = ["privacy"], keywords = ["quality", "jpeg", "compression"])]
    pub jpeg_quality: JpegQuality,
}

/// Whether other programs can record the window.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "privacy.screen_capture")]
pub struct ScreenCapture {
    /// # Hide windows from screen capture
    /// Hide Kyubi's windows from screenshots, screen recording, screen
    /// sharing and Windows Recall. While it is on, the window is blank in
    /// screen shares and screenshots you take on purpose too. Best effort:
    /// Windows 10 version 2004 and later honour it; it has no effect on
    /// current macOS or on Linux.
    #[setting(max_scope = "profile", safe = true, tags = ["privacy"], keywords = ["recall", "screenshot", "screen share"])]
    pub exclude: bool,
}

impl Default for ScreenCapture {
    /// On by default on Windows, off elsewhere (D42).
    fn default() -> Self {
        Self {
            exclude: cfg!(windows),
        }
    }
}

/// How Kyubi treats what it puts on the clipboard. Secrets, such as a
/// recovery key, are always marked as sensitive, which keeps them out of
/// clipboard history and cloud clipboards where the system supports it.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "privacy.clipboard")]
pub struct Clipboard {
    /// # Clear secrets after
    /// How many seconds a secret you copy stays on the clipboard. Kyubi then
    /// clears it, but only if it is still what the clipboard holds: anything
    /// you copied since is never wiped.
    #[setting(max_scope = "profile", tags = ["privacy"], keywords = ["copy", "recovery key", "secret", "clear"])]
    pub secret_clear_secs: u32,

    /// # Mark copied messages as sensitive
    /// Mark message text you copy as sensitive, as secrets always are. Not
    /// applied yet: Kyubi does not mark copied message text, whatever this
    /// says, and so the settings editor leaves it out.
    #[setting(safe = true, unlisted, tags = ["privacy"], keywords = ["copy", "clipboard history", "cloud clipboard"])]
    pub mark_messages: bool,
}

impl Default for Clipboard {
    /// 45 seconds, and copied message text unmarked
    /// ([privacy-and-security.md, Clipboard](../../../docs/privacy-and-security.md#clipboard)).
    fn default() -> Self {
        Self {
            secret_clear_secs: 45,
            mark_messages: false,
        }
    }
}

/// Accounts that nobody may link belong in different profiles: only the
/// profiles you connect are online. These delays also keep the accounts
/// inside one profile from starting and stopping at the same moment.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "privacy.timing")]
pub struct Timing {
    /// # Delay each account in a profile
    /// Whether an account waits its own random time before it connects when
    /// its profile is connected, and before it stops when the profile is
    /// disconnected. Off, the accounts of a profile start and stop together.
    #[setting(max_scope = "account", safe = true, tags = ["privacy"], keywords = ["delay", "startup", "linking", "accounts", "profile"])]
    pub within_profile: bool,
    /// # Longest delay
    /// The longest random wait, in seconds, of an account that waits before
    /// it starts or stops. 0 is no wait.
    #[setting(max_scope = "application", tags = ["privacy"], keywords = ["delay", "startup", "linking", "accounts"])]
    pub startup_delay_max_secs: u32,
    /// # Profiles that never run together
    /// Groups of profiles, such as `[["work", "home"]]`, by the names of
    /// their folders. Kyubi never connects two of a group at the same time:
    /// it asks before it disconnects the other, and waits a random time
    /// before it connects the one you chose.
    ///
    /// Whoever sees both profiles still sees that one goes when the other
    /// comes, and what both do over weeks. Kyubi keeps no record of when a
    /// profile ran, so nothing waits after Kyubi was restarted.
    #[setting(max_scope = "application", tags = ["privacy", "network"], keywords = ["profile", "linking", "together", "same time", "exclusive", "separate"])]
    pub apart: Vec<Vec<String>>,
    /// # Shortest wait between such profiles
    /// The least number of minutes between the end of a profile and the
    /// start of another that never runs together with it. Each wait is drawn
    /// at random between this and the longest one.
    #[setting(max_scope = "application", tags = ["privacy"], keywords = ["profile", "linking", "wait", "minutes"])]
    pub apart_min_minutes: u32,
    /// # Longest wait between such profiles
    /// The greatest number of minutes between the two.
    #[setting(max_scope = "application", tags = ["privacy"], keywords = ["profile", "linking", "wait", "minutes"])]
    pub apart_max_minutes: u32,
}

impl Default for Timing {
    /// No delays within a profile (D134); 30 seconds where they are on
    /// (D11). No profiles are kept apart, and those that are wait between 5
    /// and 30 minutes for each other (D596).
    fn default() -> Self {
        Self {
            within_profile: false,
            startup_delay_max_secs: 30,
            apart: Vec::new(),
            apart_min_minutes: 5,
            apart_max_minutes: 30,
        }
    }
}

/// When room keys are downloaded from the account's key backup. Variants are
/// listed from the safest to the least safe.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
pub enum BackupDownload {
    /// Download the whole backup once, after you recover this device with
    /// your recovery key. A message whose key reaches the backup later
    /// stays unreadable on this device.
    #[default]
    Once,
    /// Download the whole backup once after you recover, and also fetch a
    /// missing key from the backup for each message that cannot be read,
    /// for keys another of your devices backs up later. Each fetch is a
    /// request to your homeserver about one message's key.
    OnceAndPerMessage,
}

/// How far this account must trust the device that sent an encrypted
/// message before it shows the message (MSC4153). Variants are listed from
/// the safest to the least safe.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
pub enum ReceiveFrom {
    /// Only devices their owner has signed with their cross-signing
    /// identity.
    CrossSigned,
    /// Cross-signed devices, and also messages from sessions older than the
    /// record of which device sent them.
    CrossSignedOrLegacy,
    /// Any device. A message from a device its owner has not signed is
    /// shown with a warning shield before its time (D135).
    #[default]
    AnyDevice,
}

/// Which devices this account shares its room keys with, so they can read
/// what it sends (MSC4153). Variants are listed from the safest to the
/// least safe.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
#[expect(
    clippy::enum_variant_names,
    reason = "each variant is the value `security.encryption.send_to` names, ending in devices"
)]
pub enum SendTo {
    /// Only devices you have verified, or whose owner you have verified and
    /// who signed them.
    VerifiedDevices,
    /// Devices their owner has signed with their cross-signing identity.
    /// Users without such an identity cannot read what you send.
    #[default]
    CrossSignedDevices,
    /// Every device of every member, signed or not.
    AllDevices,
}

/// What happens when somebody whose space invitation shared older messages
/// ahead joins one of those rooms, and lacks the keys to messages written
/// since. Variants are listed from the one that shares the least to the one
/// that shares the most by itself.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
pub enum ShareAfterJoin {
    /// Nothing is shared, and nothing is said.
    Never,
    /// A notice in the room asks you.
    #[default]
    Ask,
    /// The keys go when you next write in the room.
    WithMyNextMessage,
    /// The keys go as soon as they join. That tells them, and the
    /// homeserver, that you are online.
    WhenTheyJoin,
}

/// Whose keys are trusted, and with whom keys are shared.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "security.encryption")]
pub struct Encryption {
    /// # Download keys from the backup
    /// When this account downloads room keys from its key backup. Read when
    /// the account starts, so a change applies to accounts added or started
    /// after it.
    #[setting(max_scope = "account", safe = "variants", tags = ["security"], keywords = ["backup", "recovery", "keys"])]
    pub backup_download: BackupDownload,

    /// # Put room keys in the backup
    /// Whether this device uploads room keys to the account's key backup on
    /// the homeserver, from which a new device reads older messages. All of
    /// them are encrypted to one key: whoever gets hold of it can read every
    /// message whose key is there. Off for a room, its keys stay on this
    /// device, and once they are nowhere else, no recovery key brings its
    /// messages back. Keys that are in the backup already stay there, and your
    /// other clients may put the same keys there.
    #[setting(safe = false, tags = ["security", "privacy"], keywords = ["backup", "recovery", "keys", "upload", "server", "megolm", "post-quantum"])]
    pub backup_upload: bool,

    /// # Decrypt messages from
    /// Which devices this account decrypts messages from: only cross-signed
    /// ones, those and sessions older than the record of the sending device,
    /// or any device. It also decides which messages another account of this
    /// profile decrypts for this one are shown. A narrower scope can make it
    /// stricter, never looser. Read when the account starts, so a change
    /// applies to accounts added or started after it.
    #[setting(max_scope = "account", merge = "tighten-only", safe = "variants", tags = ["security"], keywords = ["trust", "cross-signing", "devices", "decrypt"])]
    pub receive_from: ReceiveFrom,

    /// # Share room keys with
    /// Which devices this account shares its room keys with when it sends
    /// an encrypted message, and the history it shares when it invites
    /// someone: only verified ones, cross-signed ones, or every device. A
    /// device left out cannot read what this account sends. A narrower scope
    /// can make it stricter, never looser. Read when the account starts, so a
    /// change applies to accounts added or started after it.
    #[setting(max_scope = "account", merge = "tighten-only", safe = "variants", tags = ["security"], keywords = ["trust", "cross-signing", "devices", "encrypt", "send"])]
    pub send_to: SendTo,

    /// # Messages written after a space invitation
    /// An invitation to a space can share the older messages of its rooms
    /// ahead. If more is written there before the person joins, they lack
    /// the keys to it. This is what the invitation starts with; you can
    /// choose something else on each one.
    #[setting(max_scope = "account", safe = "variants", tags = ["security", "privacy"], keywords = ["invite", "space", "history", "share", "older messages", "keys", "join"])]
    pub share_after_join: ShareAfterJoin,
}

impl Default for Encryption {
    fn default() -> Self {
        Self {
            backup_download: BackupDownload::default(),
            backup_upload: true,
            receive_from: ReceiveFrom::default(),
            send_to: SendTo::default(),
            share_after_join: ShareAfterJoin::default(),
        }
    }
}

/// The core's own experiments; a module's are registered by `feature_flag!`.
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "labs")]
pub struct Labs {
    /// # Encrypt room names and topics
    /// Offer to encrypt a room's name, topic and pinned messages as its
    /// messages are, when you create a room and in its Manage view
    /// (MSC4362, an unfinished proposal). It can't be undone for a room, and
    /// in most other Matrix apps such a room has no name. Off, nothing
    /// offers it. Rooms that have it already are shown and kept as they are
    /// either way.
    #[setting(max_scope = "account", keywords = ["experiment", "encryption", "state", "name", "topic", "msc4362"])]
    pub encrypted_state: bool,

    /// # Menus as Windows draws them
    /// Open a right-click menu in a small window of its own, with the
    /// corners, the shadow and the blur that Windows 11 gives its own menus.
    /// It looks at your theme and at your system's transparency. It does
    /// nothing on an older Windows, on macOS or on Linux.
    #[setting(max_scope = "profile", keywords = ["experiment", "windows", "native", "acrylic", "blur", "context menu", "right-click", "popup"])]
    pub native_menus: bool,
}

/// Reading, with the keys of your other accounts in this profile, messages
/// an account cannot decrypt itself. Keys never move between accounts.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "security.key_pool")]
pub struct KeyPool {
    /// # Decrypt with other accounts
    /// Let another signed-in account of this profile decrypt, on this
    /// machine, a message this account has no key for. The message is shown
    /// with a badge naming that account, and replying to, quoting or
    /// reacting to it asks first. Nothing is sent and no key is copied.
    #[setting(max_scope = "profile", safe = false, tags = ["security"], keywords = ["keys", "decrypt", "accounts"])]
    pub enabled: bool,
}

impl Default for KeyPool {
    /// On by default (D46).
    fn default() -> Self {
        Self { enabled: true }
    }
}

/// How a new account reaches its homeserver.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DefaultPolicy {
    /// Directly: the servers see this computer's IP address.
    #[default]
    Direct,
    /// Through the Tor client that comes with Kyubi.
    Tor,
    /// Through a Tor client you run yourself.
    TorExternal,
    /// Through a SOCKS5 or HTTP proxy.
    Proxy,
}

/// How a TLS connection agrees on its key. Variants are listed from the
/// safest to the least safe.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
pub enum KeyExchange {
    /// Post-quantum with every server that supports it, and one of the older
    /// methods with the others.
    #[default]
    PostQuantum,
    /// Never post-quantum. A connection then starts with a shorter message.
    Classical,
}

/// How accounts connect, where that isn't about Tor.
#[derive(Setting, Debug, Clone, Default, PartialEq, Eq)]
#[setting(group = "network.connections")]
pub struct Network {
    /// # Connection of new accounts
    /// The connection that the form for a new account starts with. You can
    /// choose another one there, and an account keeps the one it was added
    /// with. On Tails and Whonix the form starts with the system's own Tor.
    #[setting(max_scope = "profile", tags = ["network", "privacy"], keywords = ["tor", "proxy", "socks", "direct", "login"])]
    pub default_policy: DefaultPolicy,

    /// # Key exchange of connections
    /// How the encrypted connection to a homeserver agrees on its key.
    /// Post-quantum keeps traffic that someone records today safe from
    /// computers that break the older methods later. Choose classical only if
    /// a server cannot be reached otherwise, because an old device on the way
    /// cannot take the longer first message. A login uses a new value at
    /// once. This is about the connection only: the end-to-end encryption of
    /// messages stays as it is.
    #[setting(max_scope = "account", safe = "variants", tags = ["network", "privacy", "security"], keywords = ["post-quantum", "quantum", "tls", "ml-kem", "kyber", "fingerprint", "https", "encryption"])]
    pub key_exchange: KeyExchange,

    /// # Expect a VPN
    /// This account should only be seen through a VPN on this computer, or
    /// through a proxy. When its homeserver last saw it from a network that
    /// is not known to sell a VPN or hosting, the privacy dashboard warns
    /// you. It means nothing for an account over Tor, and changes how
    /// nothing connects.
    #[setting(max_scope = "account", tags = ["privacy", "network"], keywords = ["vpn", "home", "address", "ip", "leak", "provider"])]
    pub expect_vpn: bool,

    /// # Connect over IPv4 only
    /// Connect "Direct" accounts over IPv4 only. Turn this on if your VPN
    /// tunnels only IPv4: otherwise a direct account can leave over IPv6
    /// from your real address, outside the VPN. Tor and proxy accounts only
    /// ever connect to their own endpoint and are unaffected.
    #[setting(max_scope = "account", safe = true, tags = ["network", "privacy"], keywords = ["vpn", "ipv6", "ipv4"])]
    pub ipv4_only: bool,
}

/// A country by its two letters, such as `SE`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CountryCode(pub String);

impl JsonSchema for CountryCode {
    fn schema_name() -> Cow<'static, str> {
        "CountryCode".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "pattern": "^[A-Za-z]{2}$" })
    }
}

/// Whether a VPN provider may be asked for its list of exits.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
pub enum ExitListFetch {
    /// Never. A list can still be loaded from a file.
    Never,
    /// When you press the button for it, and through the VPN only.
    #[default]
    WhenAsked,
}

/// When an account gets another VPN exit.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
pub enum ExitChange {
    /// When you ask for it. The homeserver sees one address until then.
    #[default]
    ByHand,
    /// Also each time the account's profile connects.
    WhenConnecting,
}

/// Mullvad and IVPN run a proxy on each of their servers, which answers
/// inside their VPN only. With the VPN on, each account can leave by another
/// server, so that homeservers do not see one address for all of them. The
/// VPN provider can still see that all the accounts are yours.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "network.vpn_exits")]
pub struct VpnExits {
    /// # Fetch lists of VPN exits
    /// Whether Kyubi may ask Mullvad or IVPN for the list of their exits. It
    /// does so only when you press the button for it, and only through the
    /// VPN itself. With `never` the button does nothing, and a list can
    /// still be loaded from a file.
    #[setting(max_scope = "profile", merge = "tighten-only", safe = "variants", tags = ["network", "privacy"], keywords = ["vpn", "mullvad", "ivpn", "proxy", "list", "download", "socks"])]
    pub fetch_lists: ExitListFetch,

    /// # When an account gets another VPN exit
    /// By hand, an account keeps its exit until you press "New exit". When
    /// connecting, it also gets another one each time its profile connects.
    /// An address that changes often stands out at the homeserver. An
    /// account without a VPN exit never gets one by itself.
    #[setting(max_scope = "account", safe = "variants", tags = ["network", "privacy"], keywords = ["vpn", "mullvad", "ivpn", "rotate", "change", "address", "new"])]
    pub change: ExitChange,

    /// # Countries of VPN exits
    /// The countries an exit may stand in, by their two letters, such as
    /// `SE`. Empty means any. This counts when an exit is picked; an exit
    /// the account already has stays.
    #[setting(max_scope = "account", identifies = false, tags = ["network", "privacy"], keywords = ["vpn", "mullvad", "ivpn", "country", "location", "only", "allow"])]
    pub countries: Vec<CountryCode>,

    /// # Countries without a VPN exit
    /// The countries no exit may stand in, by their two letters. This counts
    /// before the countries that are allowed.
    #[setting(max_scope = "account", identifies = false, tags = ["network", "privacy"], keywords = ["vpn", "mullvad", "ivpn", "country", "location", "never", "exclude", "block"])]
    pub avoid_countries: Vec<CountryCode>,

    /// # Prefer a VPN exit in a country of its own
    /// Pick an exit in a country where no other account has one, as long as
    /// there is such a country.
    #[setting(max_scope = "account", tags = ["network", "privacy"], keywords = ["vpn", "mullvad", "ivpn", "country", "different", "spread"])]
    pub different_countries: bool,
}

impl Default for VpnExits {
    fn default() -> Self {
        Self {
            fetch_lists: ExitListFetch::default(),
            change: ExitChange::default(),
            countries: Vec::new(),
            avoid_countries: Vec::new(),
            different_countries: true,
        }
    }
}

/// Who must use Tor, and how it connects.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "network.tor")]
pub struct Tor {
    /// # Require Tor
    /// Require Tor for every account, or for a profile's accounts when set
    /// on the profile. Accounts that do not use Tor do not start while this
    /// is on. A profile can add the requirement, never remove it.
    #[setting(max_scope = "profile", merge = "tighten-only", safe = true, tags = ["network", "security", "privacy"], keywords = ["tor", "anonymity"])]
    pub required: bool,

    /// # Use the system's Tor on Tails and Whonix
    /// On Tails and Whonix, accounts connect through the Tor that the system
    /// already runs. Kyubi never starts a second one there, and an account
    /// set up to connect any other way does not start. When this is off,
    /// Kyubi treats them like any other system.
    #[setting(max_scope = "application", tags = ["network"], keywords = ["tails", "whonix"])]
    pub detect_environment: bool,

    /// # Tor bridges
    /// Bridge lines, one an entry, for a network that blocks Tor. This file
    /// keeps them as plain text, and Kyubi reads them when it starts. Only bridges that need no transport program work so
    /// far.
    #[setting(max_scope = "application", restricted, tags = ["network"], keywords = ["bridge", "censorship", "blocked"])]
    pub bridges: Vec<String>,

    /// # Tor circuit
    /// What an account's page shows of the relays in its Tor circuit without
    /// a press. A press on a hidden IP address shows the addresses until the
    /// window loses the focus. The relay an account enters Tor through stays
    /// the same for months, so its address on two screenshots can tie them
    /// together. Nothing is asked over the network for it.
    #[setting(max_scope = "account", safe = "variants", tags = ["privacy"], keywords = ["tor", "circuit", "relay", "guard", "exit", "country", "address", "ip", "screenshot"])]
    pub circuit: TorCircuit,

    /// # Keep Tor running (minutes)
    /// How long Tor stays connected after the last account that uses it has
    /// stopped. An account that starts meanwhile connects at once. Until
    /// then Tor takes memory, and your network can see that it runs. Kyubi
    /// reads this when it starts.
    #[setting(max_scope = "application", tags = ["network"], keywords = ["stop", "helper", "linger", "wait", "idle", "minutes", "connect"])]
    pub keep_running_minutes: Within<0, 1440, 1>,
}

impl Default for Tor {
    fn default() -> Self {
        Self {
            detect_environment: true,
            bridges: Vec::new(),
            required: false,
            circuit: TorCircuit::default(),
            keep_running_minutes: Within::default(),
        }
    }
}

/// What a desktop notification shows. Variants are listed from the least
/// revealing to the most.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, SafeOrder,
)]
#[serde(rename_all = "kebab-case")]
pub enum NotifyContent {
    /// "New message" and the account's label.
    #[default]
    Generic,
    /// The sender's name as well.
    Sender,
    /// The message text as well. For an encrypted room,
    /// `notifications.details.show_encrypted_text` decides.
    Full,
}

/// A day of the week, for the quiet hours.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum QuietDay {
    /// Monday.
    Monday,
    /// Tuesday.
    Tuesday,
    /// Wednesday.
    Wednesday,
    /// Thursday.
    Thursday,
    /// Friday.
    Friday,
    /// Saturday.
    Saturday,
    /// Sunday.
    Sunday,
}

impl QuietDay {
    /// Every day, from Monday.
    pub const ALL: [Self; 7] = [
        Self::Monday,
        Self::Tuesday,
        Self::Wednesday,
        Self::Thursday,
        Self::Friday,
        Self::Saturday,
        Self::Sunday,
    ];
}

/// A time of day in 24 hours, `HH:MM`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct QuietTime(pub String);

impl JsonSchema for QuietTime {
    fn schema_name() -> Cow<'static, str> {
        "QuietTime".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "pattern": "^([01][0-9]|2[0-3]):[0-5][0-9]$" })
    }
}

/// Which messages notify, from the most to the least (D500).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum NotifyLevel {
    /// Every message.
    All,
    /// Messages that mention you or hold one of your keywords.
    #[default]
    Mentions,
    /// The same, and a room with other unread messages shows no dot.
    Quiet,
    /// Nothing, and the room shows no mark.
    Mute,
}

/// [`NotifyLevel`] for direct messages.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DirectLevel {
    /// Every message.
    #[default]
    All,
    /// Messages that mention you or hold one of your keywords.
    Mentions,
    /// The same, and a chat with other unread messages shows no dot.
    Quiet,
    /// Nothing, and the chat shows no mark.
    Mute,
    /// As in other rooms.
    Same,
}

/// What a message that addresses everyone in a room counts as (D506).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RoomMentions {
    /// A mention of you.
    #[default]
    Mention,
    /// A message like any other.
    Message,
}

/// What Kyubi's icon in the taskbar or the dock shows of the unread messages
/// that notify (D830).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum IconBadge {
    /// How many there are.
    #[default]
    Number,
    /// A dot while there are any.
    Dot,
    /// Nothing.
    Off,
}

/// Which profiles the number on the icon is of (D830).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum IconBadgeProfiles {
    /// Every connected profile, also in the background.
    #[default]
    Active,
    /// The profile the window shows.
    Shown,
}

/// How Kyubi's icon asks for attention (D831).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum IconFlash {
    /// Until you open Kyubi.
    UntilOpened,
    /// A few flashes.
    #[default]
    Brief,
    /// Not at all.
    Off,
}

/// Which messages notify.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "notifications.messages")]
pub struct Notifications {
    /// # Desktop notifications
    /// Show desktop notifications. "Do not disturb" turns this off until
    /// Kyubi exits or the time you chose.
    #[setting(session, effect = "account", keywords = ["do not disturb", "dnd"])]
    pub enabled: bool,

    /// # Which messages notify
    /// Which messages notify, and what marks a room shows. A room without a
    /// level of its own takes that of its space, then the account's, the
    /// profile's and the one for all profiles. A number on a room always
    /// counts mentions and keywords; `quiet` is `mentions` without the dot
    /// for other unread messages. `mute` for an account silences its direct
    /// messages too.
    #[setting(max_scope = "room", keywords = ["level", "mentions", "keywords", "all messages", "mute", "dot", "badge", "unread"])]
    pub level: NotifyLevel,

    /// # Which direct messages notify
    /// The same for direct messages, where the chat has no level of its
    /// own. With `same` they follow the level of other rooms. In an account
    /// whose level is `mute` they are silent.
    #[setting(max_scope = "account", keywords = ["level", "direct", "dm", "mentions", "all messages", "mute"])]
    pub direct_level: DirectLevel,

    /// # Follow levels set in other apps
    /// Where another Matrix app set how much a single room notifies, follow
    /// that here too, until the room is given a level here. Without this,
    /// such a room has the level it would have otherwise. Either way the
    /// other app keeps what it set.
    #[setting(max_scope = "room", keywords = ["level", "other apps", "clients", "push rules", "homeserver", "sync", "default"])]
    pub follow_other_apps: bool,

    /// # What `@room` counts as
    /// What a message with `@room`, which addresses everyone in the room,
    /// counts as: a `mention`, or a `message` like any other, which notifies
    /// only where all messages do. A message that mentions you as well, or
    /// has one of your keywords, counts as a mention either way.
    #[setting(max_scope = "room", keywords = ["@room", "everyone", "here", "mentions", "level", "badge"])]
    pub room_mentions: RoomMentions,

    /// # Notify for my own accounts
    /// Notify for messages that another of your accounts here sent.
    #[setting(keywords = ["own", "accounts", "self"])]
    pub from_own_accounts: bool,

    /// # Notify for messages on screen
    /// Notify also for a message that you can see already: its room or thread
    /// is open at the newest message in the window you are in, and you used
    /// Kyubi in the last five minutes.
    #[setting(max_scope = "account", keywords = ["visible", "open", "focused", "reading", "active", "screen"])]
    pub when_on_screen: bool,

    /// # Read in all accounts together
    /// What reading a message in one account does in your other accounts that
    /// have it too: nothing, count it as read there on this computer, or also
    /// tell their homeservers with a private read receipt. That shows each
    /// homeserver when you read.
    #[setting(max_scope = "profile", keywords = ["read", "accounts", "together", "sync", "receipts", "same", "duplicate"])]
    pub read_together: ReadTogether,

    /// # Which invitations notify
    /// Whose invitations to a room show a desktop notification: those of
    /// `all` people, of `known` people, with whom the account has a direct
    /// chat, or of `none`. Anybody can send you one, and chooses the names it
    /// shows. The inbox lists every invitation either way.
    #[setting(max_scope = "account", keywords = ["invite", "invitation", "spam", "strangers", "known"])]
    pub invites: InviteNotices,

    /// # Notify of requests to join
    /// Notify when somebody asks to join a room and you may let them in. The
    /// notification names nobody. The inbox lists every request either way.
    #[setting(max_scope = "room", keywords = ["knock", "request", "ask to join", "moderation"])]
    pub requests: bool,
}

impl Default for Notifications {
    fn default() -> Self {
        Self {
            enabled: true,
            level: NotifyLevel::Mentions,
            direct_level: DirectLevel::All,
            follow_other_apps: true,
            room_mentions: RoomMentions::Mention,
            from_own_accounts: false,
            when_on_screen: false,
            read_together: ReadTogether::Local,
            invites: InviteNotices::Known,
            requests: true,
        }
    }
}

/// What a desktop notification shows, which the operating system can read and
/// keep.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "notifications.details")]
pub struct NotificationDetails {
    /// # Notification content
    /// What a notification shows: `generic` ("New message" and the
    /// account), `sender` (the sender's name as well) or `full` (the message
    /// text as well, of encrypted messages too unless you turn that off
    /// below). Your operating system can read and keep what a notification
    /// shows, and may pass it on, for example to a linked phone.
    #[setting(effect = "account", safe = "variants", tags = ["privacy"], keywords = ["preview", "sender", "message", "text"])]
    pub content: NotifyContent,

    /// # Show the text of encrypted messages
    /// With the notification content `full`, show the text of messages from
    /// encrypted rooms as well. Your operating system then gets that text
    /// decrypted and can keep it. When this is off, such a notification
    /// shows the sender and "New message".
    #[setting(safe = false, tags = ["privacy"], keywords = ["encrypted", "encryption", "content", "preview", "message", "text"])]
    pub show_encrypted_text: bool,

    /// # Name the room
    /// Name the room a message is in, whatever else the notification shows.
    /// Your operating system can read and keep the name. A room without a
    /// name of its own, as most direct chats are, is not named.
    #[setting(safe = false, tags = ["privacy"], keywords = ["room", "name", "title", "content"])]
    pub show_room: bool,

    /// # Show the sender's picture
    /// Show the sender's picture in a notification. It would mean writing a
    /// decrypted image file for the operating system to read.
    #[setting(safe = false, tags = ["privacy"], keywords = ["avatar", "picture", "image"])]
    pub images: bool,

    /// # Name the account
    /// Name the account a notification is for.
    #[setting(max_scope = "account", keywords = ["account", "label"])]
    pub show_account: bool,
}

impl Default for NotificationDetails {
    fn default() -> Self {
        Self {
            content: NotifyContent::Generic,
            show_encrypted_text: true,
            show_room: false,
            images: false,
            show_account: true,
        }
    }
}

/// When no desktop notification is shown.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "notifications.quiet")]
pub struct QuietHours {
    /// # Quiet hours
    /// Show no desktop notification during the hours and days set below, by
    /// this computer's clock. Unread marks stay as they are.
    #[setting(keywords = ["quiet", "hours", "schedule", "night", "do not disturb"])]
    pub hours: bool,

    /// # Quiet from
    /// When the quiet hours begin, as a time of day such as `22:00`.
    #[setting(identifies = false, keywords = ["quiet", "hours", "begin", "start", "night"])]
    pub from: QuietTime,

    /// # Quiet until
    /// When the quiet hours end, as a time of day such as `08:00`. A time
    /// before the start is on the next day. The same time as the start means
    /// that there are none.
    #[setting(identifies = false, keywords = ["quiet", "hours", "end", "morning"])]
    pub to: QuietTime,

    /// # Days quiet hours begin on
    /// The days on which the quiet hours begin. The night before Monday
    /// morning begins on Sunday.
    #[setting(keywords = ["quiet", "hours", "days", "week", "workdays"])]
    pub days: BTreeSet<QuietDay>,

    /// # Days that are quiet throughout
    /// Days that are quiet from midnight to midnight, such as a weekend.
    #[setting(keywords = ["quiet", "days", "weekend", "whole day"])]
    pub whole_days: BTreeSet<QuietDay>,
}

impl Default for QuietHours {
    fn default() -> Self {
        Self {
            hours: false,
            from: QuietTime("22:00".to_owned()),
            to: QuietTime("08:00".to_owned()),
            days: BTreeSet::from(QuietDay::ALL),
            whole_days: BTreeSet::new(),
        }
    }
}

/// Kyubi's icon in the taskbar or the dock.
#[derive(Setting, Debug, Clone, PartialEq, Eq)]
#[setting(group = "notifications.taskbar")]
pub struct TaskbarIcon {
    /// # Badge on the taskbar icon
    /// What Kyubi's icon in the taskbar or the dock shows while unread
    /// messages that notify wait: their `number`, a `dot`, or nothing. Quiet
    /// hours and "Do not disturb" leave it as it is. Not every desktop can
    /// show one; the window's title always has the number.
    #[setting(max_scope = "application", keywords = ["badge", "taskbar", "dock", "icon", "count", "counter", "unread", "number"])]
    pub badge: IconBadge,

    /// # Profiles the badge counts
    /// Which profiles the badge and the window's title count: every
    /// connected one (`active`), or only the one the window shows
    /// (`shown`).
    #[setting(max_scope = "application", keywords = ["badge", "taskbar", "dock", "icon", "total", "profiles", "accounts"])]
    pub badge_profiles: IconBadgeProfiles,

    /// # Dot for other unread messages
    /// Show a small dot on Kyubi's icon while messages are unread that do not
    /// notify and nothing that does is. A Linux desktop that shows only
    /// numbers shows nothing for it.
    #[setting(max_scope = "application", keywords = ["badge", "dot", "taskbar", "dock", "icon", "unread"])]
    pub badge_unread: bool,
    /// # Flash the taskbar icon
    /// Flash Kyubi's icon when a notification is shown while you are in
    /// another program: a few times, or until you open Kyubi. Linux desktops
    /// mark the icon in their own way, the same for both.
    #[setting(max_scope = "application", keywords = ["flash", "blink", "bounce", "attention", "urgent", "taskbar", "dock", "icon"])]
    pub flash: IconFlash,
}

impl Default for TaskbarIcon {
    fn default() -> Self {
        Self {
            badge: IconBadge::Number,
            badge_profiles: IconBadgeProfiles::Active,
            badge_unread: false,
            flash: IconFlash::Brief,
        }
    }
}
